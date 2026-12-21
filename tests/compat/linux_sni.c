// SPDX-License-Identifier: MIT
// Build on a Linux host with libsystemd-dev. No X11 calls in this client.
#include <stdio.h>
#include <string.h>
#include <systemd/sd-bus.h>
#include <unistd.h>

#define WATCHER "org.kde.StatusNotifierWatcher"
#define SNI "org.kde.StatusNotifierItem"
#define PATH "/StatusNotifierItem"
#define TRY(call) do { int rc = (call); if (rc < 0) return rc; } while (0)
static sd_bus *bus;
static int clicked, done;

static int item(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)data; (void)error;
    if (sd_bus_message_is_method_call(m, SNI, "Activate")) {
        clicked = 1;
        TRY(sd_bus_reply_method_return(m, ""));
        TRY(sd_bus_emit_signal(bus, PATH, SNI, "NewIcon", ""));
        return 1;
    }
    if (!sd_bus_message_is_method_call(m, "org.freedesktop.DBus.Properties", "Get")) return 0;
    const char *interface, *key;
    TRY(sd_bus_message_read(m, "ss", &interface, &key));
    if (strcmp(interface, SNI)) return 0;
    if (!strcmp(key, "Status")) return sd_bus_reply_method_return(m, "v", "s", "Active");
    if (strcmp(key, "IconPixmap")) return 0;
    uint8_t icon[32 * 32 * 4];
    for (unsigned i = 0; i < sizeof icon; i += 4)
        memcpy(icon+i, clicked ? "\xff\xff\x40\x50" : "\xff\x10\xc9\x8b", 4);
    sd_bus_message *reply;
    TRY(sd_bus_message_new_method_return(m, &reply));
    TRY(sd_bus_message_open_container(reply, 'v', "a(iiay)"));
    TRY(sd_bus_message_open_container(reply, 'a', "(iiay)"));
    TRY(sd_bus_message_open_container(reply, 'r', "iiay"));
    TRY(sd_bus_message_append(reply, "ii", 32, 32));
    TRY(sd_bus_message_append_array(reply, 'y', icon, sizeof icon));
    for (int i = 0; i < 3; ++i) TRY(sd_bus_message_close_container(reply));
    TRY(sd_bus_send(bus, reply, NULL));
    sd_bus_message_unref(reply);
    puts(clicked ? "LXE_SNI_UPDATED" : "LXE_SNI_READY");
    fflush(stdout);
    if (clicked) done = 1;
    return 1;
}

int main(int argc, char **argv) {
    TRY(sd_bus_open_user(&bus));
    TRY(sd_bus_add_object(bus, NULL, PATH, item, NULL));
    const char *name = argc > 1 ? argv[1] : PATH;
    if (*name != '/') TRY(sd_bus_request_name(bus, name, 0));
    TRY(sd_bus_call_method(bus, WATCHER, "/StatusNotifierWatcher", WATCHER,
                           "RegisterStatusNotifierItem", NULL, NULL, "s", name));
    sd_bus_message *props = NULL;
    TRY(sd_bus_call_method(bus, WATCHER, "/StatusNotifierWatcher", "org.freedesktop.DBus.Properties",
                           "GetAll", NULL, &props, "s", WATCHER));
    if (sd_bus_message_has_signature(props, "a{sv}") <= 0) return 2;
    sd_bus_message_unref(props);
    props = NULL;
    TRY(sd_bus_call_method(bus, WATCHER, "/StatusNotifierWatcher", "org.freedesktop.DBus.Properties",
                           "Get", NULL, &props, "ss", WATCHER, "RegisteredStatusNotifierItems"));
    TRY(sd_bus_message_enter_container(props, 'v', "as"));
    TRY(sd_bus_message_enter_container(props, 'a', "s"));
    const char *id;
    if (sd_bus_message_read(props, "s", &id) <= 0 || !strstr(id, PATH)) return 3;
    sd_bus_message_unref(props);
    for (int i = 0; !done && i < 180; ++i) {
        int n = sd_bus_process(bus, NULL);
        if (n < 0) return 1;
        if (!n) TRY(sd_bus_wait(bus, 250000));
    }
    TRY(sd_bus_flush(bus));
    sleep(4);
    if (*name != '/') {
        TRY(sd_bus_emit_signal(bus, PATH, SNI, "NewStatus", "s", "Passive"));
        TRY(sd_bus_flush(bus));
        sleep(2);
        TRY(sd_bus_emit_signal(bus, PATH, SNI, "NewStatus", "s", "Active"));
        done = 0;
        for (int i = 0; !done && i < 40; ++i) {
            int n = sd_bus_process(bus, NULL);
            if (n < 0) return 1;
            if (!n) TRY(sd_bus_wait(bus, 250000));
        }
        TRY(sd_bus_flush(bus));
        sleep(3);
        TRY(sd_bus_release_name(bus, name));
        sleep(2);
    }
    return !done;
}
