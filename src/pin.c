// Keep existing streams linked while the default changes. A Pulse move to
// the current default sets target.object to -1 (follow default) instead.
#include <pipewire/pipewire.h>
#include <pipewire/extensions/metadata.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

struct pin {
    struct pw_registry *registry;
    struct pw_metadata *metadata;
    const uint64_t *serials;
    uint32_t *ids;
    size_t count;
    uint64_t sink;
    bool found_sink;
    const char *input;
    int seq, error;
};

static void global(void *data, uint32_t id, uint32_t permissions, const char *type,
                   uint32_t version, const struct spa_dict *props) {
    (void)permissions;
    struct pin *p = data;
    if (!props) return;
    if (!strcmp(type, PW_TYPE_INTERFACE_Metadata)) {
        const char *name = spa_dict_lookup(props, PW_KEY_METADATA_NAME);
        if (!p->metadata && name && !strcmp(name, "default"))
            p->metadata = pw_registry_bind(p->registry, id, type,
                    SPA_MIN(version, (uint32_t)PW_VERSION_METADATA), 0);
        return;
    }
    if (strcmp(type, PW_TYPE_INTERFACE_Node)) return;
    const char *value = spa_dict_lookup(props, PW_KEY_OBJECT_SERIAL);
    const char *class = spa_dict_lookup(props, PW_KEY_MEDIA_CLASS);
    if (!value || !class) return;
    uint64_t serial = strtoull(value, NULL, 10);
    if (p->input) {
        const char *name = spa_dict_lookup(props, PW_KEY_NODE_NAME);
        if (!strcmp(class, "Audio/Source") && name && !strcmp(name, p->input)) {
            p->sink = serial;
            p->found_sink = true;
        }
        if (strcmp(class, "Stream/Input/Audio")) return;
    } else {
        if (serial == p->sink && !strcmp(class, "Audio/Sink"))
            p->found_sink = true;
        if (strcmp(class, "Stream/Output/Audio")) return;
    }
    for (size_t i = 0; i < p->count; i++)
        if (p->serials[i] == serial) p->ids[i] = id;
}

static void removed(void *data, uint32_t id) {
    struct pin *p = data;
    for (size_t i = 0; i < p->count; i++)
        if (p->ids[i] == id) p->ids[i] = PW_ID_ANY;
}

static void done(void *data, uint32_t id, int seq) {
    if (id == PW_ID_CORE) ((struct pin *)data)->seq = seq;
}

static void failed(void *data, uint32_t id, int seq, int res, const char *message) {
    (void)id; (void)seq; (void)message;
    ((struct pin *)data)->error = res;
}

static const struct pw_core_events core_events = {
    PW_VERSION_CORE_EVENTS, .done = done, .error = failed
};
static const struct pw_registry_events registry_events = {
    PW_VERSION_REGISTRY_EVENTS, .global = global, .global_remove = removed
};

static int roundtrip(struct pin *p, struct pw_core *core, struct pw_loop *loop) {
    int seq = pw_core_sync(core, PW_ID_CORE, 0);
    if (seq < 0) return seq;
    struct timespec start, now;
    clock_gettime(CLOCK_MONOTONIC, &start);
    while (!p->error && p->seq != seq) {
        int rc = pw_loop_iterate(loop, 10);
        if (rc < 0 && rc != -EINTR) return rc;
        clock_gettime(CLOCK_MONOTONIC, &now);
        if (SPA_TIMESPEC_TO_NSEC(&now) - SPA_TIMESPEC_TO_NSEC(&start) > 300 * SPA_NSEC_PER_MSEC)
            return -ETIMEDOUT;
    }
    return p->error;
}

// Called after the filter has initialized PipeWire. All callbacks run on
// this thread and the connection is closed before the borrowed slice expires.
int msd_pin(const uint64_t *streams, size_t count, uint64_t sink, const char *input) {
    struct pin p = { .serials = streams, .count = count, .sink = sink, .input = input };
    struct spa_hook registry_listener, core_listener;
    struct pw_context *ctx = NULL;
    struct pw_core *core = NULL;
    int rc = -EIO;
    struct pw_loop *loop = pw_loop_new(NULL);
    if (!loop) return -ENOMEM;
    pw_loop_enter(loop);
    p.ids = calloc(count, sizeof(*p.ids));
    if (!p.ids) goto out;
    for (size_t i = 0; i < count; i++) p.ids[i] = PW_ID_ANY;
    ctx = pw_context_new(loop, NULL, 0);
    if (!ctx) goto out;
    core = pw_context_connect(ctx, NULL, 0);
    if (!core) goto out;
    pw_core_add_listener(core, &core_listener, &core_events, &p);
    p.registry = pw_core_get_registry(core, PW_VERSION_REGISTRY, 0);
    if (!p.registry) goto out;
    pw_registry_add_listener(p.registry, &registry_listener, &registry_events, &p);
    if (roundtrip(&p, core, loop) < 0 || !p.metadata || !p.found_sink) goto out;
    char target[32];
    snprintf(target, sizeof(target), "%" PRIu64, p.sink);
    for (size_t i = 0; i < count; i++) {
        if (p.ids[i] == PW_ID_ANY) {
            if (input) goto out;
            continue; // playback client exited
        }
        if (pw_metadata_set_property(p.metadata, p.ids[i], PW_KEY_TARGET_OBJECT,
                                    "Spa:Id", target) < 0) goto out;
    }
    rc = roundtrip(&p, core, loop);
out:
    if (p.metadata) pw_proxy_destroy((struct pw_proxy *)p.metadata);
    if (p.registry) pw_proxy_destroy((struct pw_proxy *)p.registry);
    if (core) pw_core_disconnect(core);
    if (ctx) pw_context_destroy(ctx);
    pw_loop_leave(loop);
    pw_loop_destroy(loop);
    free(p.ids);
    return rc;
}
