// Private PipeWire graph worker. One stereo filter per simple JACK route.
// The parent owns the write end of stdin. EOF also restores links after a GUI crash.
#define _GNU_SOURCE
#include <ctype.h>
#include <math.h>
#include <stdatomic.h>
#include <pipewire/filter.h>
#include <spa/param/audio/format-utils.h>
#include <spa/param/props.h>
#include <spa/pod/builder.h>
#include <spa/pod/iter.h>
#include <pipewire/pipewire.h>
#include <signal.h>
#include <stdio.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

enum kind { NODE, PORT, LINK, CLIENT };
struct object {
    struct object *next;
    enum kind kind;
    uint32_t id;
    uint64_t serial;
    uint64_t retry_at;
    unsigned failures;
    struct pw_properties *props;
};
// Publish both linear channel gains at once. The control loop owns the
// requested volume and mute, the RT callback alone owns ramp progress.
struct gains {
    float v[2];
};
_Static_assert(__atomic_always_lock_free(sizeof(struct gains), 0),
               "JACK requires lock-free stereo gains");
struct ramp {
    double current, step;
    float goal;
    uint32_t left;
};
struct route {
    struct route *next;
    uint64_t source, sink, from[2], to[2], original[2];
    int count, attempts;
    bool switched;
    char *sink_name;
    char playback[72];
    struct pw_filter *filter;
    void *input[2], *output[2];
    float volume[2];
    bool muted;
    _Atomic(struct gains) target;
    struct ramp ramp[2];
    struct spa_hook hook;
    struct pw_proxy *links[2];
};
static struct object *objects;
static struct route *routes;
static struct pw_main_loop *loop;
static struct pw_context *context;
static struct pw_core *core;
static struct pw_registry *registry;
static struct spa_source *timer;
static int ending;
static void switch_ready(void);

static const char *prop(struct object *o, const char *k) {
    return o ? pw_properties_get(o->props, k) ?: "" : "";
}
static uint32_t num(struct object *o, const char *k) {
    return pw_properties_get_uint32(o->props, k, SPA_ID_INVALID);
}
static struct object *by_id(uint32_t id) {
    for (struct object *o = objects; o; o = o->next)
        if (o->id == id)
            return o;
    return NULL;
}
static struct object *by_serial(uint64_t serial) {
    for (struct object *o = objects; o; o = o->next)
        if (o->serial == serial)
            return o;
    return NULL;
}
static struct object *named(const char *name) {
    for (struct object *o = objects; o; o = o->next)
        if (o->kind == NODE && !strcmp(prop(o, "node.name"), name))
            return o;
    return NULL;
}
// Keep the earliest deadline. Continuous registry churn must not starve
// discovery, and a quiet registry must still wake up after a failed link.
static uint64_t wake_at;
static uint64_t now_ms(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (uint64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000;
}
static void schedule_at(uint64_t at) {
    if (wake_at && wake_at <= at)
        return;
    wake_at = at;
    struct timespec deadline = {.tv_sec = at / 1000, .tv_nsec = (at % 1000) * 1000000};
    pw_loop_update_timer(pw_main_loop_get_loop(loop), timer, &deadline, NULL, true);
}
static void schedule(void) {
    schedule_at(now_ms() + 60);
}
static void retry(struct object *src) {
    src->retry_at = now_ms() + (250u << src->failures);
    if (src->failures < 5)
        src->failures++;
    schedule_at(src->retry_at);
}
static void added(void *data, uint32_t id, uint32_t perms, const char *type, uint32_t version,
                  const struct spa_dict *props) {
    (void)data;
    (void)perms;
    (void)version;
    if (!props)
        return;
    enum kind kind;
    if (!strcmp(type, PW_TYPE_INTERFACE_Node))
        kind = NODE;
    else if (!strcmp(type, PW_TYPE_INTERFACE_Port))
        kind = PORT;
    else if (!strcmp(type, PW_TYPE_INTERFACE_Link))
        kind = LINK;
    else if (!strcmp(type, PW_TYPE_INTERFACE_Client))
        kind = CLIENT;
    else
        return;
    struct object *o = calloc(1, sizeof *o);
    if (!o)
        return;
    o->id = id;
    o->kind = kind;
    o->props = pw_properties_new_dict(props);
    if (!o->props) {
        free(o);
        return;
    }
    o->serial = pw_properties_get_uint64(o->props, "object.serial", 0);
    o->next = objects;
    objects = o;
    if (kind == LINK && !ending)
        switch_ready();
    schedule();
}
static void removed(void *data, uint32_t id) {
    (void)data;
    for (struct object **p = &objects; *p; p = &(*p)->next)
        if ((*p)->id == id) {
            struct object *o = *p;
            *p = o->next;
            pw_properties_free(o->props);
            free(o);
            schedule();
            break;
        }
}
static const struct pw_registry_events registry_events = {
    PW_VERSION_REGISTRY_EVENTS, .global = added, .global_remove = removed};
static struct pw_proxy *connect_ports(struct object *a, struct object *b, bool linger) {
    struct pw_properties *p = pw_properties_new("object.linger", linger ? "true" : "false", NULL);
    pw_properties_setf(p, "link.output.port", "%u", a->id);
    pw_properties_setf(p, "link.input.port", "%u", b->id);
    pw_properties_setf(p, "link.output.node", "%u", num(a, "node.id"));
    pw_properties_setf(p, "link.input.node", "%u", num(b, "node.id"));
    struct pw_proxy *link = pw_core_create_object(core, "link-factory", PW_TYPE_INTERFACE_Link,
                                                  PW_VERSION_LINK, &p->dict, 0);
    pw_properties_free(p);
    return link;
}
static const struct spa_pod *controls(struct route *r, struct spa_pod_builder *b) {
    uint32_t map[] = {SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR};
    return spa_pod_builder_add_object(
        b, SPA_TYPE_OBJECT_Props, SPA_PARAM_Props, SPA_PROP_mute, SPA_POD_Bool(r->muted),
        SPA_PROP_channelVolumes, SPA_POD_Array(sizeof(float), SPA_TYPE_Float, 2, r->volume),
        SPA_PROP_channelMap, SPA_POD_Array(sizeof(uint32_t), SPA_TYPE_Id, 2, map));
}

static void params(void *data, void *port, uint32_t id, const struct spa_pod *param) {
    struct route *r = data;
    if (port || id != SPA_PARAM_Props || !param || !spa_pod_is_object(param))
        return;
    const struct spa_pod_prop *p;
    SPA_POD_OBJECT_FOREACH((const struct spa_pod_object *)param, p) {
        if (p->key == SPA_PROP_mute)
            spa_pod_get_bool(&p->value, &r->muted);
        if (p->key == SPA_PROP_channelVolumes) {
            float v[2];
            if (spa_pod_copy_array(&p->value, SPA_TYPE_Float, v, 2) == 2 && isfinite(v[0]) &&
                isfinite(v[1]) && v[0] >= 0 && v[1] >= 0)
                memcpy(r->volume, v, sizeof v);
        }
    }
    struct gains g = {{0, 0}};
    if (!r->muted)
        memcpy(g.v, r->volume, sizeof g.v);
    atomic_store_explicit(&r->target, g, memory_order_relaxed);
    // Pulse must see the requested level even during a fade or while muted.
    uint8_t buf[1024];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(buf, sizeof buf);
    const struct spa_pod *props = controls(r, &b);
    pw_filter_update_params(r->filter, NULL, &props, 1);
}

static void process(void *data, struct spa_io_position *position) {
    struct route *r = data;
    struct gains target = atomic_load_explicit(&r->target, memory_order_relaxed);
    uint32_t n = position->clock.duration;
    for (int i = 0; i < 2; i++) {
        const float *in = pw_filter_get_dsp_buffer(r->input[i], n);
        float *out = pw_filter_get_dsp_buffer(r->output[i], n);
        struct ramp *a = &r->ramp[i];
        // Retarget from the last rendered sample, including mid-fade reversals.
        if (target.v[i] != a->goal) {
            a->goal = target.v[i];
            a->left = SPA_MAX(1u, position->clock.rate.denom / 50); // 20 ms
            a->step = (a->goal - a->current) / a->left;
        }
        for (uint32_t j = 0; j < n; j++) {
            if (a->left)
                a->current = --a->left ? a->current + a->step : a->goal;
            if (out)
                out[j] = in ? in[j] * a->current : 0;
        }
    }
}

static const struct pw_filter_events events = {PW_VERSION_FILTER_EVENTS, .param_changed = params,
                                               .process = process};

static void *audio_port(struct route *r, enum pw_direction dir, const char *name, const char *ch) {
    return pw_filter_add_port(r->filter, dir, PW_FILTER_PORT_FLAG_MAP_BUFFERS, 1,
                              pw_properties_new("format.dsp", "32 bit float mono audio",
                                                "port.name", name, "audio.channel", ch, NULL),
                              NULL, 0);
}

// OpenAL does not reconnect its JACK outputs after a device disappears.
// Only adopt an unpatched, unambiguous stereo pair. Never replace a custom patch.
static bool orphan_pair(struct object *src, uint64_t from[2]) {
    if (strncmp(prop(src, "node.name"), "alsoft", 6))
        return false;
    for (struct object *o = objects; o; o = o->next) {
        if (o->kind == LINK && num(o, "link.output.node") == src->id)
            return false;
        if (o->kind != PORT || num(o, "node.id") != src->id ||
            strcmp(prop(o, "port.direction"), "out"))
            continue;
        const char *name = prop(o, "port.name");
        int i = !strcmp(name, "channel_1") ? 0 : !strcmp(name, "channel_2") ? 1 : -1;
        if (i < 0 || from[i] || !strstr(prop(o, "format.dsp"), "audio"))
            return false;
        from[i] = o->serial;
    }
    return from[0] && from[1];
}

static void start(struct object *src, struct object *sink) {
    struct route *r = calloc(1, sizeof *r);
    if (!r)
        return;
    r->source = src->serial;
    if (!sink) {
        if (!orphan_pair(src, r->from))
            goto skip;
        r->count = 2;
    } else {
        r->sink = sink->serial;
    }
    // Leave complex multi-output patches alone. Keep each physical channel pairing.
    for (struct object *o = objects; o; o = o->next) {
        if (o->kind != LINK || num(o, "link.output.node") != src->id)
            continue;
        if (!sink || num(o, "link.input.node") != sink->id || r->count == 2)
            goto skip;
        struct object *a = by_id(num(o, "link.output.port")), *b = by_id(num(o, "link.input.port"));
        if (!a || !b || !strstr(prop(a, "format.dsp"), "audio"))
            goto skip;
        int i = !strcmp(prop(b, "audio.channel"), "FL")   ? 0
                : !strcmp(prop(b, "audio.channel"), "FR") ? 1
                                                          : -1;
        if (i < 0 || r->from[i])
            goto skip;
        r->from[i] = a->serial;
        r->to[i] = b->serial;
        r->original[i] = o->serial;
        r->count++;
    }
    if (r->count != 2 || !src->serial || (sink && !sink->serial))
        goto skip;
    struct object *client = by_id(num(src, "client.id"));
    const char *app = prop(client, "application.name");
    const char *name = prop(src, "node.name");
    char label[96], path[128], cwd[4096];
    snprintf(path, sizeof path, "/proc/%s/cwd", prop(client, "pipewire.sec.pid"));
    ssize_t n = readlink(path, cwd, sizeof cwd - 1);
    if (n > 0)
        cwd[n] = 0;
    if (!strncmp(name, "alsoft", 6) && n > 0 && strstr(cwd, "/.minecraft"))
        app = "Minecraft";
    else if (!*app || !strcmp(app, "java"))
        app = name;
    snprintf(label, sizeof label, "%.90s", app);
    // Keep application IDs compatible with existing mixer profiles.
    for (char *p = label; *p; p++)
        if (!isalnum((unsigned char)*p) && !strchr(" ._-", *p))
            *p = '_';
    snprintf(r->playback, sizeof r->playback, "fq-jack-out-%lu", (unsigned long)r->source);
    // Keep an explicit secondary output on its own device. Only the sink
    // receiving FaderQ EQ should follow the default through EQ and bypass.
    bool follow_default = !sink;
    for (struct object *o = objects; o; o = o->next) {
        if (!sink || o->kind != LINK || num(o, "link.input.node") != sink->id)
            continue;
        const char *from = prop(by_id(num(o, "link.output.node")), "node.name");
        if (!strncmp(from, "faderq.eq.", 10) && strstr(from, ".out"))
            follow_default = true;
    }
    struct pw_properties *props = pw_properties_new(
        "node.name", r->playback, "media.class", "Stream/Output/Audio", "node.autoconnect", "true",
        "application.name", label, "media.name", label, "node.restore-props", "false",
        "stream.dont-remix", "true", "audio.channels", "2", "audio.position", "[ FL FR ]", NULL);
    if (!props)
        goto failed;
    pw_properties_setf(props, "application.id", "jack.%s", label);
    r->sink_name = strdup(prop(sink, "node.name"));
    if (!r->sink_name || (sink && !*r->sink_name)) {
        pw_properties_free(props);
        goto failed;
    }
    if (!follow_default) {
        pw_properties_set(props, "target.object", r->sink_name);
        pw_properties_set(props, "node.linger", "true");
    }
    r->filter = pw_filter_new(core, label, props);
    if (!r->filter)
        goto failed;
    pw_filter_add_listener(r->filter, &r->hook, &events, r);
    atomic_init(&r->target, ((struct gains){{1, 1}}));
    for (int i = 0; i < 2; i++) {
        r->volume[i] = 1;
        r->ramp[i].goal = r->ramp[i].current = 1;
        r->input[i] =
            audio_port(r, PW_DIRECTION_INPUT, i ? "input_FR" : "input_FL", i ? "FR" : "FL");
        if (!r->input[i])
            goto failed;
    }
    uint8_t buf[1024];
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(buf, sizeof buf);
    struct spa_audio_info_raw info = {.format = SPA_AUDIO_FORMAT_F32P,
                                      .channels = 2,
                                      .position = {SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR}};
    const struct spa_pod *initial[] = {controls(r, &b),
                                       spa_format_audio_raw_build(&b, SPA_PARAM_EnumFormat, &info),
                                       spa_format_audio_raw_build(&b, SPA_PARAM_Format, &info)};
    if (pw_filter_connect(r->filter, PW_FILTER_FLAG_RT_PROCESS | PW_FILTER_FLAG_INACTIVE, initial,
                          3) < 0)
        goto failed;
    r->next = routes;
    routes = r;
    schedule();
    return;
failed:
    retry(src);
    if (r->filter)
        pw_filter_destroy(r->filter);
skip:
    free(r->sink_name);
    free(r);
}
static bool connected(struct object *port, struct object *dst) {
    if (!port || !dst)
        return false;
    for (struct object *o = objects; o; o = o->next)
        if (o->kind == LINK && num(o, "link.output.port") == port->id &&
            num(o, "link.input.node") == dst->id)
            return true;
    return false;
}
static bool ready(struct object *out) {
    int count = 0;
    for (struct object *o = objects; o; o = o->next)
        if (o->kind == LINK && out && num(o, "link.output.node") == out->id)
            count++;
    return count >= 2;
}
// Cut over as soon as both new links are confirmed. Never disconnect a
// half-patched source, or use a numeric ID that the server has since reused.
static void switch_ready(void) {
    for (struct route *r = routes; r; r = r->next) {
        if (r->switched || !r->links[0] || !r->links[1])
            continue;
        struct object *in = named(r->playback);
        if (!connected(by_serial(r->from[0]), in) || !connected(by_serial(r->from[1]), in) ||
            !ready(in))
            continue;
        if (r->sink) {
            struct object *left = by_serial(r->original[0]), *right = by_serial(r->original[1]);
            if (!left || !right)
                continue;
            pw_registry_destroy(registry, left->id);
            pw_registry_destroy(registry, right->id);
        }
        r->switched = true;
        struct object *src = by_serial(r->source);
        if (src)
            src->failures = 0;
    }
}
static void restore(struct route *r) {
    if (!r->sink)
        return; // No original links to put back.
    struct object *sink = named(r->sink_name);
    if (!sink || strcmp(prop(sink, "media.class"), "Audio/Sink"))
        return;
    for (int i = 0; i < r->count; i++) {
        struct object *a = by_serial(r->from[i]), *b = by_serial(r->to[i]);
        // A replug creates new ports even though the device name is stable.
        if (!b)
            for (struct object *o = objects; o; o = o->next)
                if (o->kind == PORT && num(o, "node.id") == sink->id &&
                    !strcmp(prop(o, "port.direction"), "in") &&
                    !strcmp(prop(o, "audio.channel"), i ? "FR" : "FL")) {
                    b = o;
                    break;
                }
        if (!a || !b || connected(a, sink))
            continue;
        // A new connection made by the user overrides the original route.
        bool external = false;
        for (struct object *o = objects; o; o = o->next)
            if (o->kind == LINK && num(o, "link.output.port") == a->id &&
                strcmp(prop(by_id(num(o, "link.input.node")), "node.name"), r->playback))
                external = true;
        if (!external)
            connect_ports(a, b, true);
    }
}
static void dispose(struct route *r) {
    for (int i = 0; i < r->count; i++)
        if (r->links[i])
            pw_proxy_destroy(r->links[i]);
    if (r->filter) {
        spa_hook_remove(&r->hook);
        pw_filter_destroy(r->filter);
    }
    free(r->sink_name);
    free(r);
}
static void reconcile(void *data, uint64_t expirations) {
    (void)data;
    (void)expirations;
    wake_at = 0;
    if (ending)
        return;
    for (struct route **p = &routes; *p;) {
        struct route *r = *p;
        struct object *in = named(r->playback);
        // After cutover the original device is only needed for restoration.
        // Keep the game connected while its output is temporarily unplugged.
        bool valid = by_serial(r->source) && (!r->sink || r->switched || by_serial(r->sink)) &&
                     pw_filter_get_state(r->filter, NULL) != PW_FILTER_STATE_ERROR;
        bool linked = true;
        for (int i = 0; i < r->count; i++) {
            valid = valid && by_serial(r->from[i]) && (!r->sink || r->switched || by_serial(r->to[i]));
            linked = linked && connected(by_serial(r->from[i]), in);
        }
        if (!r->sink) {
            struct object *source = by_serial(r->source);
            for (struct object *o = objects; source && o; o = o->next)
                if (o->kind == LINK && num(o, "link.output.node") == source->id &&
                    (!in || num(o, "link.input.node") != in->id))
                    valid = false;
        }
        if (!valid || (!r->switched && ++r->attempts > 35) || (r->switched && !linked)) {
            struct object *src = by_serial(r->source);
            if (src)
                retry(src);
            if (r->switched)
                restore(r);
            *p = r->next;
            dispose(r);
            continue;
        }
        if (!r->switched) {
            // WirePlumber waits for output port creation after negotiating
            // the stream format. Keep the RT callback inactive until both exist.
            if (in && !r->output[0]) {
                for (int i = 0; i < 2; ++i)
                    r->output[i] = audio_port(r, PW_DIRECTION_OUTPUT, i ? "output_FR" : "output_FL",
                                              i ? "FR" : "FL");
                if (!r->output[0] || !r->output[1] || pw_filter_set_active(r->filter, true) < 0)
                    r->attempts = 35;
            }
            schedule();
            if (in && ready(in)) {
                for (struct object *o = objects; o; o = o->next) {
                    if (o->kind != PORT || num(o, "node.id") != in->id ||
                        strcmp(prop(o, "port.direction"), "in"))
                        continue;
                    int i = !strcmp(prop(o, "audio.channel"), "FL")   ? 0
                            : !strcmp(prop(o, "audio.channel"), "FR") ? 1
                                                                      : -1;
                    if (i >= 0 && !r->links[i])
                        r->links[i] = connect_ports(by_serial(r->from[i]), o, false);
                }
            }
        }
        p = &r->next;
    }
    for (struct object *o = objects; o; o = o->next) {
        struct object *src, *sink;
        if (o->kind == LINK) {
            src = by_id(num(o, "link.output.node"));
            sink = by_id(num(o, "link.input.node"));
            if (strcmp(prop(sink, "media.class"), "Audio/Sink"))
                continue;
        } else if (o->kind == NODE && !strncmp(prop(o, "node.name"), "alsoft", 6)) {
            src = o;
            sink = NULL;
        } else {
            continue;
        }
        if (!src || strcmp(prop(src, "client.api"), "jack"))
            continue;
        if (src->retry_at > now_ms()) {
            schedule_at(src->retry_at);
            continue;
        }
        struct route *r = routes;
        while (r && r->source != src->serial)
            r = r->next;
        if (!r)
            start(src, sink);
    }
}
static void done(void *data, uint32_t id, int seq) {
    (void)data;
    (void)id;
    if (ending && seq == ending)
        pw_main_loop_quit(loop);
}
static void stop(void *data, int fd, uint32_t mask) {
    (void)data;
    (void)fd;
    (void)mask;
    if (ending)
        return;
    for (struct route *r = routes; r; r = r->next)
        if (r->switched)
            restore(r);
    ending = pw_core_sync(core, PW_ID_CORE, 0);
}
static void error(void *data, uint32_t id, int seq, int res, const char *msg) {
    (void)data;
    (void)id;
    (void)seq;
    (void)msg;
    if (res == -EPIPE)
        pw_main_loop_quit(loop);
}
static const struct pw_core_events core_events = {PW_VERSION_CORE_EVENTS, .done = done,
                                                  .error = error};
int fq_jack_worker(void) {
    struct stat input;
    if (fstat(0, &input) < 0 || !S_ISFIFO(input.st_mode))
        return 1;
    // A group shutdown must let the parent close its pipe before we exit.
    signal(SIGTERM, SIG_IGN);
    signal(SIGINT, SIG_IGN);
    pw_init(NULL, NULL);
    loop = pw_main_loop_new(NULL);
    if (!loop)
        return 1;
    struct pw_loop *l = pw_main_loop_get_loop(loop);
    context = pw_context_new(l, NULL, 0);
    if (!context || !(core = pw_context_connect(context, NULL, 0)))
        return 1;
    struct spa_hook a, b;
    pw_core_add_listener(core, &a, &core_events, NULL);
    registry = pw_core_get_registry(core, PW_VERSION_REGISTRY, 0);
    timer = pw_loop_add_timer(l, reconcile, NULL);
    pw_registry_add_listener(registry, &b, &registry_events, NULL);
    if (!pw_loop_add_io(l, 0, SPA_IO_HUP | SPA_IO_ERR, false, stop, NULL))
        return 1;
    pw_main_loop_run(loop);
    while (routes) {
        struct route *r = routes;
        routes = r->next;
        dispose(r);
    }
    return 0;
}
