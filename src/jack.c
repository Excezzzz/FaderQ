// Private PipeWire graph worker. No JACK server, audio recording or RT callbacks.
// The parent owns the write end of stdin. EOF also restores links after a GUI crash.
#define _GNU_SOURCE
#include <ctype.h>
#include <pipewire/impl-module.h>
#include <pipewire/pipewire.h>
#include <signal.h>
#include <stdio.h>
#include <sys/stat.h>
#include <unistd.h>

enum kind { NODE, PORT, LINK, CLIENT };
struct object {
    struct object *next;
    enum kind kind;
    uint32_t id;
    uint64_t serial;
    bool failed;
    struct pw_properties *props;
};
struct route {
    struct route *next;
    uint64_t source, sink, from[2], to[2], original[2];
    int count, attempts;
    bool switched;
    int missing;
    char capture[72], playback[72];
    struct pw_impl_module *module;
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
static void schedule(void) {
    struct timespec delay = {.tv_nsec = 60000000};
    pw_loop_update_timer(pw_main_loop_get_loop(loop), timer, &delay, NULL, false);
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
static void gone(void *data) {
    struct route *r = data;
    r->module = NULL;
    schedule();
}
static const struct pw_impl_module_events module_events = {PW_VERSION_IMPL_MODULE_EVENTS,
                                                           .destroy = gone};

static void start(struct object *src, struct object *sink) {
    struct route *r = calloc(1, sizeof *r);
    if (!r)
        return;
    r->source = src->serial;
    r->sink = sink->serial;
    // Leave complex multi-output patches alone. Keep each physical channel pairing.
    for (struct object *o = objects; o; o = o->next) {
        if (o->kind != LINK || num(o, "link.output.node") != src->id)
            continue;
        if (num(o, "link.input.node") != sink->id || r->count == 2)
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
    if (r->count != 2 || !src->serial || !sink->serial)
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
    // Never interpolate arbitrary client strings into SPA configuration.
    for (char *p = label; *p; p++)
        if (!isalnum((unsigned char)*p) && !strchr(" ._-", *p))
            *p = '_';
    snprintf(r->capture, sizeof r->capture, "fq-jack-in-%lu", (unsigned long)r->source);
    snprintf(r->playback, sizeof r->playback, "fq-jack-out-%lu", (unsigned long)r->source);
    // Keep an explicit secondary output on its own device. Only the sink
    // receiving FaderQ EQ should follow the default through EQ and bypass.
    char target[96];
    snprintf(target, sizeof target, "target.object=%lu", (unsigned long)sink->serial);
    for (struct object *o = objects; o; o = o->next) {
        if (o->kind != LINK || num(o, "link.input.node") != sink->id)
            continue;
        const char *from = prop(by_id(num(o, "link.output.node")), "node.name");
        if (!strncmp(from, "faderq.eq.", 10) && strstr(from, ".out"))
            target[0] = 0;
    }
    char args[1536];
    snprintf(args, sizeof args,
             "{ audio.position=[FL FR] capture.props={ node.name=%s node.autoconnect=false "
             "node.virtual=true stream.dont-remix=true } playback.props={ node.name=%s "
             "application.name=\"%s\" application.id=\"jack.%s\" media.name=\"%s\" "
             "node.restore-props=false %s } }",
             r->capture, r->playback, label, label, label, target);
    r->module = pw_context_load_module(context, "libpipewire-module-loopback", args, NULL);
    if (!r->module) {
        src->failed = true;
        fprintf(stderr, "JACK bridge unavailable for %s: %s\n", label, strerror(errno));
        goto skip;
    }
    pw_impl_module_add_listener(r->module, &r->hook, &module_events, r);
    r->next = routes;
    routes = r;
    schedule();
    return;
skip:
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
        struct object *in = named(r->capture);
        if (!connected(by_serial(r->from[0]), in) || !connected(by_serial(r->from[1]), in) ||
            !ready(named(r->playback)))
            continue;
        struct object *left = by_serial(r->original[0]), *right = by_serial(r->original[1]);
        if (!left || !right)
            continue;
        pw_registry_destroy(registry, left->id);
        pw_registry_destroy(registry, right->id);
        r->switched = true;
    }
}
static void restore(struct route *r) {
    for (int i = 0; i < r->count; i++) {
        struct object *a = by_serial(r->from[i]), *b = by_serial(r->to[i]);
        if (!a || !b || connected(a, by_serial(r->sink)))
            continue;
        // A new connection made by the user overrides the original route.
        bool external = false;
        for (struct object *o = objects; o; o = o->next)
            if (o->kind == LINK && num(o, "link.output.port") == a->id &&
                strcmp(prop(by_id(num(o, "link.input.node")), "node.name"), r->capture))
                external = true;
        if (!external)
            connect_ports(a, b, true);
    }
}
static void dispose(struct route *r) {
    for (int i = 0; i < r->count; i++)
        if (r->links[i])
            pw_proxy_destroy(r->links[i]);
    if (r->module) {
        spa_hook_remove(&r->hook);
        pw_impl_module_destroy(r->module);
    }
    free(r);
}
static void reconcile(void *data, uint64_t expirations) {
    (void)data;
    (void)expirations;
    if (ending)
        return;
    for (struct route **p = &routes; *p;) {
        struct route *r = *p;
        struct object *in = named(r->capture), *out = named(r->playback);
        bool valid = by_serial(r->source) && by_serial(r->sink) && r->module;
        bool linked = true;
        for (int i = 0; i < r->count; i++) {
            valid = valid && by_serial(r->from[i]) && by_serial(r->to[i]);
            linked = linked && connected(by_serial(r->from[i]), in);
        }
        if (r->switched && !ready(out)) {
            if (++r->missing > 15)
                valid = false;
            else
                schedule();
        } else
            r->missing = 0;
        if (!valid || (!r->switched && ++r->attempts > 35) || (r->switched && !linked)) {
            struct object *src = by_serial(r->source);
            if (src && by_serial(r->sink))
                src->failed = true;
            if (r->switched)
                restore(r);
            *p = r->next;
            dispose(r);
            continue;
        }
        if (!r->switched) {
            schedule();
            if (ready(out) && in) {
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
        if (o->kind != LINK)
            continue;
        struct object *src = by_id(num(o, "link.output.node")),
                      *sink = by_id(num(o, "link.input.node"));
        if (!src || src->failed || strcmp(prop(src, "client.api"), "jack") ||
            strcmp(prop(sink, "media.class"), "Audio/Sink"))
            continue;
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
