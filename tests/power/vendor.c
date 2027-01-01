// Special keys on devices of their own against a model of the firmware. No
// access to the host's hardware.
#define WMI_TEST
#include "events.c"

static uacpi_namespace_node *at(const char *path)
{
    uacpi_namespace_node *node;
    assert(uacpi_namespace_node_find(UACPI_NULL, path, &node) == UACPI_STATUS_OK);
    return node;
}
static void tell(const char *device, const char *method, unsigned count, uint64_t a, uint64_t b)
{
    assert(event_call(at(device), method, count, a, b, UACPI_NULL) == UACPI_STATUS_OK);
    work();
}
static void nothing(void) { assert(!events && !pressed); }
static void two(uint32_t first, uint32_t second)
{
    assert(events == 2 && !pressed && seen[0].kind == first && seen[1].kind == second);
    events = 0;
}
#define PANA "\\_SB.PANA"
#define TOSH "\\_SB.TOSH"
#define TOS2 "\\_SB.TOS2"
#define FUJI "\\_SB.FUJI"

static void panasonic(void)
{
    tell(PANA, "FIRE", 1, 0x82, 0);
    expect(EVENT_BRIGHTNESS_UP, 2);
    tell(PANA, "FIRE", 1, 0x02, 0); /* released */
    tell(PANA, "FIRE", 1, 0x84, 0); /* mute, also sent by the keyboard */
    tell(PANA, "FIRE", 1, 0x89, 0);
    tell(PANA, "FIRE", 1, 0, 0);
    tell(PANA, "OTHR", 1, 0x81, 0);
    nothing();
    tell(PANA, "FIRE", 1, 0x07, 0); /* firmware without a press */
    expect(EVENT_SLEEP_BUTTON, 7);
    tell(PANA, "FIRE", 1, 0x87, 0); /* and with one */
    expect(EVENT_SLEEP_BUTTON, 7);
    tell(PANA, "FIRE", 1, 0x07, 0);
    nothing();
}
static void toshiba(void)
{
    assert(named(TOSH ".ENAD") == 1 && named(TOSH ".MODE") == 9);
    assert(named(TOSH ".QUEO") == 1 && !named(TOSH ".SCIO"));
    tell(TOSH, "PUSH", 2, 0x140, 0x13f);
    two(EVENT_BRIGHTNESS_DOWN, EVENT_DISPLAY);
    tell(TOSH, "PUSH", 2, 0x101, 0x181); /* pressed and released */
    expect_key(0x120);
    tell(TOSH, "PUSH", 2, 0x100, 0x1430);
    nothing();
    tell(TOSH, "SOFF", 1, 0, 0); /* switched itself off */
    tell(TOSH, "PUSH", 2, 0x142, 0);
    expect(EVENT_WIRELESS, 0x142);
    /* Firmware that only fails must not keep the worker busy. */
    uint64_t before = named(TOSH ".CALL");
    tell(TOSH, "SDED", 1, 1, 0);
    tell(TOSH, "PUSH", 2, 0x142, 0);
    nothing();
    assert(named(TOSH ".CALL") == before + 3);
    tell(TOSH, "SDED", 1, 0, 0);
    /* Keyboards with the other row, but not of the first kind */
    tell(TOSH, "SROW", 2, 0, 0x11);
    vendor_start();
    tell(TOSH, "PUSH", 2, 0x13d, 0);
    expect(EVENT_BRIGHTNESS_UP, 0x13d);
    tell(TOSH, "SROW", 2, 0, 0x10);
    vendor_start();
    tell(TOSH, "PUSH", 2, 0x13d, 0);
    expect(EVENT_SLEEP_BUTTON, 0x13d);
    assert(!named(TOSH ".SCIO"));
    /* INFO comes first where it exists. */
    vendor_keys.toshiba = at(TOS2);
    vendor_start();
    assert(vendor_keys.toshiba_info && !vendor_keys.toshiba_queue);
    tell(TOS2, "FIRE", 1, 0x13b, 0);
    expect(EVENT_LOCK, 0x13b);
    tell(TOS2, "FIRE", 1, 0x1bb, 0);
    nothing();
    /* Not touched next to the event that marks faulty methods */
    wmi_keys.events = 1;
    wmi_keys.event[0].vendor = WMI_HUAWEI;
    vendor_start();
    wmi_keys.events = 0;
    tell(TOS2, "FIRE", 1, 0x13b, 0);
    nothing();
}
static void fujitsu(void)
{
    assert(!named(FUJI ".LEFT")); /* old presses are gone */
    tell(FUJI, "PUSH", 2, 0x410, 0x420);
    two(EVENT_FAVORITE, EVENT_WIRELESS);
    tell(FUJI, "PUSH", 2, 0x40000410, 0x40000000); /* other bits, then released */
    expect(EVENT_FAVORITE, 0x410);
    tell(FUJI, "SFLG", 1, 1u << 29 | 1u << 26 | 1u << 8, 0);
    expect(EVENT_TOUCHPAD, 1u << 26); /* 29 is not offered, 8 is the lid */
    tell(FUJI, "SFLG", 1, 1u << 5, 0);
    expect(EVENT_WIRELESS, 1u << 5);
    /* A queue that never ends */
    uint64_t before = named(FUJI ".CALL");
    tell(FUJI, "SSTK", 1, 0x415, 0);
    tell(FUJI, "SFLG", 1, 0, 0);
    nothing();
    assert(named(FUJI ".CALL") == before + 101);
    tell(FUJI, "SSTK", 1, 0, 0);
    /* No flags at all: they are not asked for again. */
    tell(FUJI, "SABL", 1, 0x80000000u, 0);
    vendor_start();
    before = named(FUJI ".CALL");
    tell(FUJI, "SFLG", 1, 1u << 26, 0);
    nothing();
    assert(named(FUJI ".CALL") == before + 1);
}
static void radio(void)
{
    tell("\\_SB.RAD0", "FIRE", 1, 0x80, 0);
    expect(EVENT_WIRELESS, 0);
    tell("\\_SB.RAD1", "FIRE", 1, 0x88, 0);
    expect(EVENT_WIRELESS, 0);
    tell("\\_SB.RAD0", "FIRE", 1, 0x88, 0);
    tell("\\_SB.RAD1", "FIRE", 1, 0x80, 0);
    tell("\\_SB.RAD0", "FIRE", 1, 0x86, 0); /* elsewhere a brightness key */
    nothing();
}

int main(int argc, char **argv)
{
    assert(argc == 2);
    load(argv[1]);
    uacpi_u32 found;
    anyos_request_power();
    assert(anyos_firmware_discover(NULL, 0, &found, NULL) == UACPI_STATUS_OK);
    assert(anyos_power_init(read_ec, write_ec) && anyos_events_start() == 1);
    assert((anyos_events_summary() & 0x100ff) == 0x10000);
    nothing();
    panasonic();
    toshiba();
    fujitsu();
    radio();
    uacpi_state_reset();
    puts("PASS keys of Panasonic, Toshiba, Fujitsu and separate radio buttons");
    return 0;
}
