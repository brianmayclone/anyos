// Special keys through WMI against a model of the firmware. No access to the
// host's hardware. The model holds the events of every vendor in one device.
#define WMI_TEST
#include "events.c"

static uacpi_namespace_node *wmi;
static uint64_t of(const char *name)
{
    uacpi_u64 value;
    assert(uacpi_eval_simple_integer(wmi, name, &value) == UACPI_STATUS_OK);
    return value;
}
static void tell(const char *method, uint64_t value)
{
    assert(event_call(wmi, method, 1, value, 0, UACPI_NULL) == UACPI_STATUS_OK);
}
static void fire(uint8_t event)
{
    tell("FIRE", event);
    work();
}
static void number(uint8_t event, uint64_t value)
{
    tell("SETN", value);
    fire(event);
}
static void bytes(uint8_t event, const void *data, unsigned length)
{
    uint8_t all[32] = {0};
    memcpy(all, data, length);
    uacpi_object *args[2] = {
        uacpi_object_create_buffer((uacpi_data_view){.const_bytes = all, .length = sizeof all}),
        uacpi_object_create_integer(length),
    };
    assert(uacpi_execute(wmi, "SETD", &(uacpi_object_array){args, 2}) == UACPI_STATUS_OK);
    uacpi_object_unref(args[0]);
    uacpi_object_unref(args[1]);
    fire(event);
}
static void nothing(void) { assert(!events && !pressed); }
static void two(uint32_t first, uint32_t second)
{
    assert(events == 2 && !pressed && seen[0].kind == first && seen[1].kind == second);
    events = 0;
}

static void dell(void)
{
    const uint16_t mic[] = {2, 0x10, 0x150}, mute[] = {2, 0x10, 0x109}, level[] = {3, 0, 0xe006, 7};
    bytes(0xd0, mic, sizeof mic);
    expect(EVENT_MIC_MUTE, 0x150);
    bytes(0xd0, mute, sizeof mute);
    expect_key(0x120);
    bytes(0xd0, level, sizeof level); /* followed by the level, which is no key */
    expect(EVENT_BRIGHTNESS_UP, 0xe006);
    const uint16_t several[] = {2, 0x10, 0x57, 2, 0, 0xe00b, 0};
    bytes(0xd0, several, sizeof several);
    two(EVENT_BRIGHTNESS_DOWN, EVENT_DISPLAY);
    /* The keyboard sends these itself, or they only tell what happened. */
    const uint16_t silent[][3] = {{2, 0, 0xe020}, {2, 0, 0xe045}, {2, 0x10, 0x153}, {2, 0x11, 0x150}, {2, 0x12, 0x150}};
    for (unsigned i = 0; i < 5; i++) bytes(0xd0, silent[i], 6);
    /* Lengths that do not fit */
    const uint16_t bad[][3] = {{0, 0x10, 0x150}, {3, 0x10, 0x150}, {0xffff, 0x10, 0x150}, {1, 0, 0xe006}};
    for (unsigned i = 0; i < 4; i++) bytes(0xd0, bad[i], 6);
    bytes(0xd0, mic, 1);
    bytes(0xd0, mic, 3);
    nothing();
    tell("SETV", 0); /* old firmware: rubbish behind the first event */
    wmi_start();
    bytes(0xd0, several, sizeof several);
    expect(EVENT_BRIGHTNESS_DOWN, 0x57);
}
static void hp(void)
{
    const uint32_t key[] = {4, 0}, wide[] = {4, 0, 0, 0}, omen[] = {0x1d, 0x21a5}, dock[] = {1, 0x270};
    tell("SETH", 0x270);
    bytes(0x80, key, sizeof key);
    expect(EVENT_MIC_MUTE, 0x270);
    tell("SETH", 2);
    bytes(0x80, wide, sizeof wide);
    expect(EVENT_BRIGHTNESS_UP, 2);
    bytes(0x80, omen, sizeof omen);
    expect(EVENT_FAVORITE, 0x21a5);
    bytes(0x80, dock, sizeof dock);
    bytes(0x80, key, 7);
    tell("SETF", 6); /* the firmware refuses */
    bytes(0x80, key, sizeof key);
    tell("SETF", 0);
    tell("SETH", 0x21a4); /* a lock of the Windows key: only a message */
    bytes(0x80, key, sizeof key);
    nothing();
}
static void others(void)
{
    assert(of("INIT") >= 1);
    number(0xff, 0x7c);
    expect(EVENT_MIC_MUTE, 0x7c);
    number(0xff, 0x10030); /* only 16 bits count */
    expect_key(0x130);
    number(0xff, 0x2b);
    number(0xff, 0x57);
    nothing();

    const uint8_t pad[8] = {1, 0x82}, volume[8] = {1, 0x48}, turbo[8] = {7, 0x82}, off[8] = {1, 0x87};
    bytes(0xbc, pad, 8);
    expect(EVENT_TOUCHPAD, 0x82);
    bytes(0xbc, off, 8);
    expect(EVENT_POWER_BUTTON, 0);
    bytes(0xbc, volume, 8);
    bytes(0xbc, turbo, 8);
    bytes(0xbc, pad, 4);
    nothing();

    number(0xd1, 0xd3);
    expect_key(0x12e);
    number(0xa0, 0x287);
    expect(EVENT_MIC_MUTE, 0x287);
    tell("SETH", 0x286);
    number(0xa0, 0x80); /* the key is in the block that costs time */
    expect_key(0x130);
    assert(!of("COST"));
    number(0xe0, 0x3e);
    expect(EVENT_MIC_MUTE, 0x3e);
    number(0xe0, 3);
    nothing();

    number(0xb0, 0x70);
    expect(EVENT_SETTINGS, 0x70);
    number(0xb1, 0x10000000);
    expect(EVENT_KEYBOARD_LIGHT, 0x10000000);
    number(0xb0, 0xf020000); /* reading mode */
    nothing();
    number(0xb2, 0);
    expect(EVENT_FAVORITE, 0);
    uint32_t redmi[8] = {0x1b01};
    bytes(0xb3, redmi, sizeof redmi);
    expect(EVENT_SETTINGS, 0x1b01);
    redmi[0] = 0x11801;
    bytes(0xb3, redmi, sizeof redmi);
    expect(EVENT_FAVORITE, 0x11801);
    bytes(0xb3, redmi, 31);
    redmi[0] = 0x11901; /* released */
    bytes(0xb3, redmi, sizeof redmi);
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
    assert((anyos_events_summary() & 0xff) == 128);
    assert(uacpi_namespace_node_find(UACPI_NULL, "\\_SB.WMI0", &wmi) == UACPI_STATUS_OK);
    assert(wmi_keys.events == 11 && of("LIVE") == 0x11 && of("INIT") == 1);

    dell();
    hp();
    others();
    /* Events nobody knows or that have no instance are not even read. */
    uint64_t before = of("READ");
    number(0xa1, 0x287);
    number(0xa2, 0x287);
    nothing();
    assert(of("READ") == before);
    /* Data of the wrong kind */
    number(0xd0, 0x150);
    number(0xbc, 0x82);
    bytes(0xff, "\x7c", 1);
    nothing();
    assert(of("READ") == before + 3);
    /* With a display device in the firmware, brightness comes from there. */
    event_bus.panel = wmi;
    number(0xff, 0x2f);
    nothing();
    number(0xff, 0x7c);
    expect(EVENT_MIC_MUTE, 0x7c);
    uacpi_state_reset();
    puts("PASS keys through WMI of Dell, HP, ASUS, Acer, MSI, Huawei, Lenovo, LG and Xiaomi");
    return 0;
}
