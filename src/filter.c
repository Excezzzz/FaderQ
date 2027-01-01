// Own a private PipeWire client context for each filter. No server-side modules.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <math.h>
#include <sys/mman.h>
#include <unistd.h>
#include <pipewire/pipewire.h>
#include <pipewire/impl-module.h>
#include <spa/param/props.h>
#include <spa/pod/builder.h>
#include <stdio.h>
#include <stdlib.h>

struct filter {
    struct pw_thread_loop *loop;
    struct pw_context *context;
    struct pw_core *core;
    struct pw_registry *registry;
    struct pw_node *node;
    struct spa_hook registry_listener, core_listener, node_listener;
    enum pw_node_state state;
    char *name;
    void *module;
    const char *const *controls;
    size_t count;
    void (*publish)(const float *);
    float *latest;
    bool dirty;
    bool (*return_dry)(void);
    unsigned (*reduction)(void);
    unsigned (*rate)(void);
    float (*input_peak)(void);
    size_t (*soundpad)(const float *, size_t);
    void (*clear_soundpad)(void);
    uint32_t id;
    uint32_t eq_out;
    struct { uint32_t link, port; } links[16];
    bool stopped, running;
};

static void node_info(void *data, const struct pw_node_info *info) {
    struct filter *f = data;
    if (info->change_mask & PW_NODE_CHANGE_MASK_STATE) {
        if (f->state == PW_NODE_STATE_RUNNING && info->state != PW_NODE_STATE_RUNNING &&
            f->clear_soundpad) f->clear_soundpad();
        f->state = info->state;
    }
}

static const struct pw_node_events node_events = {
    PW_VERSION_NODE_EVENTS, .info = node_info
};

static void found(void *data, uint32_t id, uint32_t permissions, const char *type,
                  uint32_t version, const struct spa_dict *props) {
    (void)permissions;
    struct filter *f = data;
    if (!props) return;
    if (f->eq_out && !strcmp(type, PW_TYPE_INTERFACE_Link)) {
        const char *node = spa_dict_lookup(props, PW_KEY_LINK_OUTPUT_NODE);
        const char *port = spa_dict_lookup(props, PW_KEY_LINK_OUTPUT_PORT);
        if (!node || !port || strtoul(node, NULL, 10) != f->eq_out) return;
        for (size_t i = 0; i < SPA_N_ELEMENTS(f->links); ++i) {
            if (f->links[i].link) continue;
            f->links[i].link = id;
            f->links[i].port = strtoul(port, NULL, 10);
            break;
        }
        return;
    }
    if (strcmp(type, PW_TYPE_INTERFACE_Node)) return;
    const char *name = spa_dict_lookup(props, PW_KEY_NODE_NAME);
    if (name && !strcmp(f->name, "faderq.eq") && !strcmp(name, "faderq.eq.out"))
        f->eq_out = id;
    if (f->node || !name || strcmp(name, f->name)) return;
    f->id = id;
    f->node = pw_registry_bind(f->registry, id, type, SPA_MIN(version, (uint32_t)PW_VERSION_NODE), 0);
    if (f->node) pw_node_add_listener(f->node, &f->node_listener, &node_events, f);
    pw_thread_loop_signal(f->loop, false);
}

static void removed(void *data, uint32_t id) {
    struct filter *f = data;
    if (f->node && id == f->id) f->stopped = true;
    if (!f->eq_out) return;
    if (id == f->eq_out) {
        f->eq_out = 0;
        memset(f->links, 0, sizeof(f->links));
    }
    for (size_t i = 0; i < SPA_N_ELEMENTS(f->links); ++i)
        if (f->links[i].link == id) f->links[i].link = 0;
}

// Count distinct output ports. Fan-out from one side is still mono.
unsigned msd_eq_channels(struct filter *f) {
    unsigned count = 0;
    uint32_t first = 0;
    pw_thread_loop_lock(f->loop);
    for (size_t i = 0; i < SPA_N_ELEMENTS(f->links); ++i) {
        if (!f->links[i].link) continue;
        if (count && first != f->links[i].port) { count = 2; break; }
        first = f->links[i].port;
        count = 1;
    }
    pw_thread_loop_unlock(f->loop);
    return count;
}

static void failed(void *data, uint32_t id, int seq, int res, const char *msg) {
    (void)seq; (void)msg;
    struct filter *f = data;
    if (id == PW_ID_CORE || res == -EPIPE ||
        (f->node && id == pw_proxy_get_id((struct pw_proxy *)f->node))) {
        f->stopped = true;
        pw_thread_loop_signal(f->loop, false);
    }
}
static const struct pw_registry_events registry_events = {
    PW_VERSION_REGISTRY_EVENTS, .global = found, .global_remove = removed
};
static const struct pw_core_events core_events = {
    PW_VERSION_CORE_EVENTS, .error = failed
};

void msd_close(struct filter *f) {
    if (f->running) pw_thread_loop_stop(f->loop);
    if (f->node) pw_proxy_destroy((struct pw_proxy *)f->node);
    if (f->registry) pw_proxy_destroy((struct pw_proxy *)f->registry);
    if (f->core) pw_core_disconnect(f->core);
    if (f->context) pw_context_destroy(f->context);
    if (f->loop) pw_thread_loop_destroy(f->loop);
    if (f->module) dlclose(f->module);
    free(f->latest);
    free(f->name);
    free(f);
}

int msd_memfd(void) {
    return memfd_create("msd-dsp", MFD_CLOEXEC);
}

// Each filter has a distinct anonymous module and its own completion flag.
// Wait outside the RT loop. An idle/disconnected node may never process a block.
bool msd_fade_out(struct filter *f) {
    for (int i = 0; i < 250; i++) {
        if (f->return_dry()) return true;
        pw_thread_loop_lock(f->loop);
        bool idle = f->stopped || f->state == PW_NODE_STATE_IDLE ||
                    f->state == PW_NODE_STATE_SUSPENDED || f->state == PW_NODE_STATE_ERROR;
        pw_thread_loop_unlock(f->loop);
        if (idle) return false;
        usleep(1000);
    }
    return f->return_dry();
}

static struct filter *start_module(struct filter *f, const char *module,
                                   const char *args, const char *name) {
    f->name = strdup(name);
    f->loop = pw_thread_loop_new("msd-filter", NULL);
    if (!f->name || !f->loop) goto fail;
    f->context = pw_context_new(pw_thread_loop_get_loop(f->loop), NULL, 0);
    if (!f->context) goto fail;
    f->core = pw_context_connect(f->context, NULL, 0);
    if (!f->core) goto fail;
    pw_core_add_listener(f->core, &f->core_listener, &core_events, f);
    f->registry = pw_core_get_registry(f->core, PW_VERSION_REGISTRY, 0);
    if (!f->registry) goto fail;
    pw_registry_add_listener(f->registry, &f->registry_listener, &registry_events, f);
    if (!pw_context_load_module(f->context, module, args, NULL)) goto fail;
    if (pw_thread_loop_start(f->loop) < 0) goto fail;
    f->running = true;
    pw_thread_loop_lock(f->loop);
    struct timespec deadline;
    pw_thread_loop_get_time(f->loop, &deadline, SPA_NSEC_PER_SEC);
    while (!f->node && !f->stopped)
        if (pw_thread_loop_timed_wait_full(f->loop, &deadline) < 0) break;
    bool ready = f->node && !f->stopped;
    pw_thread_loop_unlock(f->loop);
    if (ready) return f;
fail:
    msd_close(f);
    return NULL;
}

struct filter *msd_mirror_open(const char *args, const char *name) {
    struct filter *f = calloc(1, sizeof(*f));
    if (!f) return NULL;
    return start_module(f, "libpipewire-module-combine-stream", args, name);
}

struct filter *msd_open(const char *args, const char *name, const char *path, size_t bands) {
    struct filter *f = calloc(1, sizeof(*f));
    if (!f) return NULL;
    f->module = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (!f->module) goto fail;
    f->return_dry = dlsym(f->module, "msd_return_dry");
    f->reduction = dlsym(f->module, "msd_reduction");
    f->rate = dlsym(f->module, "msd_sample_rate");
    f->input_peak = dlsym(f->module, "msd_input_peak");
    f->soundpad = dlsym(f->module, "msd_soundpad");
    f->clear_soundpad = dlsym(f->module, "msd_clear_soundpad");
    if (!f->soundpad || !f->clear_soundpad) goto fail;
    if (!f->input_peak || !f->return_dry || !f->reduction || !f->rate) goto fail;
    const char *const *(*configure)(size_t, size_t *) = dlsym(f->module, "msd_configure");
    if (!configure) goto fail;
    f->controls = configure(bands, &f->count);
    f->publish = dlsym(f->module, "msd_publish");
    f->latest = calloc(f->count, sizeof(float));
    if (!f->controls || !f->publish || !f->latest) goto fail;
    return start_module(f, "libpipewire-module-filter-chain", args, name);
fail:
    msd_close(f);
    return NULL;
}

// Keep the diagnostic SPA properties up to date while idle. Never request
// a PipeWire node parameter change in the middle of rendering a preset.
static int mirror_idle(struct filter *f) {
    uint8_t bytes[16384] __attribute__((aligned(8)));
    struct spa_pod_builder b = SPA_POD_BUILDER_INIT(bytes, sizeof(bytes));
    struct spa_pod_frame object, params;
    spa_pod_builder_push_object(&b, &object, SPA_TYPE_OBJECT_Props, SPA_PARAM_Props);
    spa_pod_builder_prop(&b, SPA_PROP_params, 0);
    spa_pod_builder_push_struct(&b, &params);
    for (size_t i = 0; i < f->count; i++) {
        char key[48];
        snprintf(key, sizeof(key), "trim:%s", f->controls[i]);
        if (spa_pod_builder_string(&b, key) < 0 || spa_pod_builder_float(&b, f->latest[i]) < 0)
            return -ENOSPC;
    }
    spa_pod_builder_pop(&b, &params);
    struct spa_pod *pod = spa_pod_builder_pop(&b, &object);
    if (!pod) return -ENOSPC;
    return pw_node_set_param(f->node, SPA_PARAM_Props, 0, pod);
}

int msd_update(struct filter *f, const float *values, size_t count) {
    if (values) {
        if (count != f->count) return -EINVAL;
        for (size_t i = 0; i < count; i++)
            if (!isfinite(values[i])) return -EINVAL;
        // The module is private to this graph and outlives this call.
        // Publish before taking the loop lock, especially for privacy mute.
        f->publish(values);
        memcpy(f->latest, values, count * sizeof(float));
        f->dirty = true;
    }
    pw_thread_loop_lock(f->loop);
    int result = f->stopped ? -EPIPE : 0;
    if (!result && f->dirty && f->state != PW_NODE_STATE_RUNNING) {
        result = mirror_idle(f);
        if (result >= 0) f->dirty = false;
    }
    pw_thread_loop_unlock(f->loop);
    return result;
}

size_t msd_filter_soundpad(struct filter *f, const float *pcm, size_t frames) {
    // Serialize the producer with node state transitions, never with the DSP.
    pw_thread_loop_lock(f->loop);
    size_t accepted = !f->stopped && f->state == PW_NODE_STATE_RUNNING
        ? f->soundpad(pcm, frames) : 0;
    pw_thread_loop_unlock(f->loop);
    return accepted;
}

float msd_filter_input_peak(struct filter *f) {
    return f->input_peak();
}

unsigned msd_filter_rate(struct filter *f) {
    return f->rate();
}

float msd_gain_reduction(struct filter *f) {
    pw_thread_loop_lock(f->loop);
    bool active = !f->stopped && f->state == PW_NODE_STATE_RUNNING;
    pw_thread_loop_unlock(f->loop);
    return active ? f->reduction() * .01f : 0;
}
