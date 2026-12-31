// The scalar SPA volume multiplies the channel volumes exposed to Pulse.
// Leave the mixer, stream restore, mute and channel balance entirely alone.
#include <pipewire/pipewire.h>
#include <spa/param/props.h>
#include <spa/pod/builder.h>
#include <spa/pod/parser.h>
#include <math.h>
#include <unistd.h>

struct duck {
    struct pw_main_loop *loop;
    struct pw_context *context;
    struct pw_core *core;
    struct pw_registry *registry;
    struct spa_hook registry_listener, core_listener;
    struct spa_list streams;
    bool failed, restoring;
};

struct playback {
    struct spa_list link;
    struct pw_node *node;
    struct spa_hook listener;
    uint32_t id;
    float original, current, sent;
    bool ready, pending;
};

static void props(void *data, int seq, uint32_t id, uint32_t index,
                  uint32_t next, const struct spa_pod *param) {
    (void)seq; (void)index; (void)next;
    struct playback *s = data;
    float volume;
    if (id != SPA_PARAM_Props || !param ||
        spa_pod_parse_object(param, SPA_TYPE_OBJECT_Props, NULL,
                             SPA_PROP_volume, SPA_POD_Float(&volume)) < 0 ||
        !isfinite(volume) || volume < 0) return;
    if (!s->ready || (volume != s->sent && volume != s->current)) {
        // Another controller changed even the scalar. Restore its new value.
        s->original = volume;
        s->ready = true;
        s->pending = false;
    }
    s->current = volume;
    if (volume == s->sent) s->pending = false;
}

static const struct pw_node_events node_events = {
    PW_VERSION_NODE_EVENTS, .param = props
};

static void found(void *data, uint32_t id, uint32_t permissions, const char *type,
                  uint32_t version, const struct spa_dict *props) {
    struct duck *d = data;
    if (d->restoring || !props || strcmp(type, PW_TYPE_INTERFACE_Node) ||
        !(permissions & PW_PERM_W)) return;
    const char *class = spa_dict_lookup(props, PW_KEY_MEDIA_CLASS);
    const char *name = spa_dict_lookup(props, PW_KEY_NODE_NAME);
    const char *app = spa_dict_lookup(props, PW_KEY_APP_NAME);
    if (!class || strcmp(class, "Stream/Output/Audio") ||
        (app && !strcmp(app, "FaderQ Preview")) ||
        (name && (!strncmp(name, "faderq.", 7) || !strncmp(name, "msd.", 4)))) return;
    struct playback *s = calloc(1, sizeof(*s));
    if (!s) { d->failed = true; return; }
    s->id = id;
    s->node = pw_registry_bind(d->registry, id, type, SPA_MIN(version, (uint32_t)PW_VERSION_NODE), 0);
    if (!s->node) { free(s); return; }
    spa_list_append(&d->streams, &s->link);
    pw_node_add_listener(s->node, &s->listener, &node_events, s);
    uint32_t params[] = { SPA_PARAM_Props };
    pw_node_subscribe_params(s->node, params, 1);
}

static void release(struct playback *s) {
    spa_list_remove(&s->link);
    pw_proxy_destroy((struct pw_proxy *)s->node);
    free(s);
}

static void removed(void *data, uint32_t id) {
    struct duck *d = data;
    struct playback *s;
    spa_list_for_each(s, &d->streams, link) {
        if (s->id == id) { release(s); return; }
    }
}

static void failed(void *data, uint32_t id, int seq, int res, const char *msg) {
    (void)seq; (void)msg;
    if (id == PW_ID_CORE || res == -EPIPE) ((struct duck *)data)->failed = true;
}

static const struct pw_registry_events registry_events = {
    PW_VERSION_REGISTRY_EVENTS, .global = found, .global_remove = removed
};
static const struct pw_core_events core_events = {
    PW_VERSION_CORE_EVENTS, .error = failed
};

static void set_gain(struct playback *s, float gain) {
    uint8_t bytes[128];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(bytes, sizeof(bytes));
    const struct spa_pod *param = spa_pod_builder_add_object(&b,
        SPA_TYPE_OBJECT_Props, SPA_PARAM_Props, SPA_PROP_volume, SPA_POD_Float(gain));
    s->sent = gain;
    s->pending = pw_node_set_param(s->node, SPA_PARAM_Props, 0, param) >= 0;
}

// Called only on the preview worker, including teardown. One outstanding
// write per node keeps subscriptions from mistaking our own fade for user input.
bool fq_duck_tick(struct duck *d, float step) {
    for (int i = 0; i < 8; i++) {
        if (pw_loop_iterate(pw_main_loop_get_loop(d->loop), 0) <= 0) break;
    }
    if (!step) return !d->failed;
    struct playback *s;
    spa_list_for_each(s, &d->streams, link) {
        if (!s->ready || s->pending) continue;
        float delta = s->original * step;
        float gain = d->restoring ? fminf(s->original, s->current + delta)
                                  : fmaxf(0, s->current - delta);
        if (gain != s->current) set_gain(s, gain);
    }
    return !d->failed;
}

void fq_duck_close(struct duck *d) {
    struct playback *s, *tmp;
    if (d->registry) {
        d->restoring = true;
        for (int i = 0; i < 160 && !spa_list_is_empty(&d->streams); i++) {
            fq_duck_tick(d, i % 4 == 0 ? 1.f / 32 : 0);
            usleep(1000);
        }
        spa_list_for_each(s, &d->streams, link)
            if (s->ready && (s->pending || s->current != s->original))
                set_gain(s, s->original);
        // Flush the final exact levels before dropping the proxies.
        for (int i = 0; i < 5; i++) pw_loop_iterate(pw_main_loop_get_loop(d->loop), 2);
        spa_list_for_each_safe(s, tmp, &d->streams, link) release(s);
        pw_proxy_destroy((struct pw_proxy *)d->registry);
    }
    if (d->core) pw_core_disconnect(d->core);
    if (d->context) pw_context_destroy(d->context);
    if (d->loop) pw_main_loop_destroy(d->loop);
    free(d);
}

// The processed source has already initialized PipeWire.
struct duck *fq_duck_open(void) {
    struct duck *d = calloc(1, sizeof(*d));
    if (!d) return NULL;
    spa_list_init(&d->streams);
    d->loop = pw_main_loop_new(NULL);
    if (d->loop) d->context = pw_context_new(pw_main_loop_get_loop(d->loop), NULL, 0);
    if (d->context) d->core = pw_context_connect(d->context, NULL, 0);
    if (d->core) d->registry = pw_core_get_registry(d->core, PW_VERSION_REGISTRY, 0);
    if (!d->registry) { fq_duck_close(d); return NULL; }
    pw_core_add_listener(d->core, &d->core_listener, &core_events, d);
    pw_registry_add_listener(d->registry, &d->registry_listener, &registry_events, d);
    return d;
}
