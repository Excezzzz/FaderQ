// Run only against the private null device created by scripts/test-jack.sh.
#include <jack/jack.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static jack_port_t *ports[2];
static int render(jack_nframes_t n, void *arg) {
    (void)arg;
    for (int i = 0; i < 2; i++) {
        float *samples = jack_port_get_buffer(ports[i], n);
        for (jack_nframes_t j = 0; j < n; j++)
            samples[j] = i ? -0.05f : 0.05f;
    }
    return 0;
}
int main(void) {
    if (!getenv("PIPEWIRE_RUNTIME_DIR") ||
        !strstr(getenv("PIPEWIRE_RUNTIME_DIR"), "/target/pw-test"))
        return 1;
    jack_client_t *c = jack_client_open("alsoft", JackNoStartServer, NULL);
    if (!c)
        return 1;
    for (int i = 0; i < 2; i++) {
        ports[i] = jack_port_register(c, i ? "channel_2" : "channel_1", JACK_DEFAULT_AUDIO_TYPE,
                                      JackPortIsOutput, 0);
        if (!ports[i])
            return 2;
    }
    if (jack_set_process_callback(c, render, NULL) || jack_activate(c))
        return 3;
    const char **inputs = jack_get_ports(c, "MSD_Test.*", JACK_DEFAULT_AUDIO_TYPE, JackPortIsInput);
    if (!inputs || !inputs[0] || !inputs[1])
        return 4;
    for (int i = 0; i < 2; i++)
        if (jack_connect(c, jack_port_name(ports[i]), inputs[i]))
            return 5;
    jack_free(inputs);
    sleep(20);
    return 0;
}
