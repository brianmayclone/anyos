// Keys of an IdeaPad against a model of the firmware. No access to the host's
// hardware.
#define WMI_TEST
#include "events.c"

static uacpi_namespace_node *ideapad;
static void press(uint64_t keys)
{
    assert(event_call(ideapad, "KEY", 1, keys, 0, UACPI_NULL) == UACPI_STATUS_OK);
    work();
}
/* The first eight keys come from one register, the others from a second. */
static void keys_of_both(void)
{
    static const struct { unsigned bit, kind; } all[] = {
        {5, EVENT_TOUCHPAD}, {6, EVENT_DISPLAY}, {7, EVENT_CAMERA}, {8, EVENT_MIC_MUTE}, {13, EVENT_WIRELESS},
    };
    for (unsigned i = 0; i < 5; i++) {
        press(1u << all[i].bit);
        expect(all[i].kind, all[i].bit);
    }
    press(1 << 7 | 1 << 8);
    assert(events == 2 && seen[0].kind == EVENT_CAMERA && seen[1].kind == EVENT_MIC_MUTE);
    events = 0;
    press(1 << 0 | 1 << 9 | 1 << 10);
    assert(!events && !pressed);
}

int main(int argc, char **argv)
{
    assert(argc == 2);
    load(argv[1]);
    uacpi_u32 found;
    anyos_request_power();
    assert(anyos_firmware_discover(NULL, 0, &found, NULL) == UACPI_STATUS_OK);
    assert(anyos_power_init(read_ec, write_ec) && anyos_events_start() == 1);
    assert(uacpi_namespace_node_find(UACPI_NULL, "\\_SB.VPC0", &ideapad) == UACPI_STATUS_OK);
    keys_of_both();
    uacpi_state_reset();
    puts("PASS keys of an IdeaPad from both registers");
    return 0;
}
