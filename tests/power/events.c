// Firmware events against emulated registers: the interrupt, the embedded
// controller, buttons, lid and special keys. No access to the host's hardware.
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <uacpi/acpi.h>
#include <uacpi/kernel_api.h>
#include "../../kernel/src/arch/x86/pad_aml/discover.c"

static struct acpi_rsdp rsdp;
static struct acpi_fadt fadt;
static struct { struct acpi_sdt_hdr hdr; uint8_t entry[8]; } xsdt;
static uint8_t dsdt[8192];
static size_t dsdt_len;

/* Fixed registers at 0x600, general events at 0x620, the switch at 0xb2 */
static uint8_t pm[8], gpe[4];
static uacpi_interrupt_handler sci;
static uacpi_handle sci_ctx;
static int connected;
static struct { uacpi_work_handler run; uacpi_handle ctx; } queue[32];
static unsigned queued;
static uint8_t ec[256], waiting[8];
static unsigned queries;
static struct { uint32_t kind, value; } seen[32];
static unsigned events;

void anyos_power_event(uacpi_u32 kind, uacpi_u32 value)
{
    assert(events < 32);
    seen[events].kind = kind;
    seen[events++].value = value;
}
static uint32_t keys[8];
static unsigned pressed;
void anyos_firmware_key(uacpi_u32 code) { assert(pressed < 8); keys[pressed++] = code; }
static unsigned buttons[2], sources[256];
static uint8_t handler_kinds[256];
void anyos_event_source(uacpi_u16 number, uacpi_u8 handler, uacpi_u8 edge)
{
    assert(number < 256);
    ++sources[number];
    handler_kinds[number] = (uint8_t)(handler << 1 | (edge != 0));
}
void anyos_event_button(uacpi_u32 sleep) { ++buttons[sleep]; }
void anyos_connect_sci(void) { connected = 1; }
uacpi_u32 anyos_ec_query(void)
{
    if (!queries) return 0;
    uint8_t first = waiting[0];
    memmove(waiting, waiting + 1, --queries);
    return first;
}
static uint32_t read_ec(uint8_t at) { return ec[at]; }
static uint32_t write_ec(uint8_t at, uint8_t value) { ec[at] = value; return 1; }

static void checksum(void *table, size_t size, size_t offset)
{
    uint8_t *b = table;
    b[offset] = 0;
    for (size_t i = 0; i < size; i++) if (i != offset) b[offset] -= b[i];
}
uacpi_status uacpi_kernel_get_rsdp(uacpi_phys_addr *out) { *out = 0x1000; return UACPI_STATUS_OK; }
void *uacpi_kernel_map(uacpi_phys_addr at, uacpi_size length)
{
    const struct { uint64_t at; size_t length; void *data; } all[] = {
        {0x1000, sizeof rsdp, &rsdp}, {0x2000, sizeof xsdt, &xsdt},
        {0x3000, sizeof fadt, &fadt}, {0x4000, dsdt_len, dsdt},
    };
    for (size_t i = 0; i < 4; i++)
        if (at >= all[i].at && at - all[i].at + length <= all[i].length)
            return (uint8_t *)all[i].data + (at - all[i].at);
    return UACPI_MAP_FAILED;
}
void uacpi_kernel_unmap(void *p, uacpi_size n) { (void)p; (void)n; }
void uacpi_kernel_log(uacpi_log_level l, const char *m) { (void)l; fputs(m, stderr); }
void *uacpi_kernel_alloc(uacpi_size n) { return malloc(n); }
void uacpi_kernel_free(void *p) { free(p); }
uacpi_u64 uacpi_kernel_get_nanoseconds_since_boot(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
void uacpi_kernel_stall(uacpi_u8 us) { (void)us; }
void uacpi_kernel_sleep(uacpi_u64 ms) { (void)ms; }
uacpi_handle uacpi_kernel_create_semaphore(uacpi_u32 n)
{ uint32_t *v = malloc(sizeof *v); *v = n; return v; }
void uacpi_kernel_free_semaphore(uacpi_handle h) { free(h); }
uacpi_status uacpi_kernel_wait_for_semaphore(uacpi_handle h, uacpi_u16 t)
{ (void)t; uint32_t *v = h; if (!*v) return UACPI_STATUS_TIMEOUT; --*v; return UACPI_STATUS_OK; }
void uacpi_kernel_signal_semaphore(uacpi_handle h) { ++*(uint32_t *)h; }
uacpi_thread_id uacpi_kernel_get_thread_id(void) { return (uacpi_thread_id)1; }
uacpi_interrupt_state uacpi_kernel_disable_interrupts(void) { return 0; }
void uacpi_kernel_restore_interrupts(uacpi_interrupt_state s) { (void)s; }
uacpi_handle uacpi_kernel_create_spinlock(void) { return uacpi_kernel_create_semaphore(1); }
void uacpi_kernel_free_spinlock(uacpi_handle h) { free(h); }
uacpi_cpu_flags uacpi_kernel_lock_spinlock(uacpi_handle h)
{ assert(uacpi_kernel_wait_for_semaphore(h, 0) == UACPI_STATUS_OK); return 0; }
void uacpi_kernel_unlock_spinlock(uacpi_handle h, uacpi_cpu_flags f)
{ (void)f; uacpi_kernel_signal_semaphore(h); }
uacpi_status uacpi_kernel_pci_device_open(uacpi_pci_address a, uacpi_handle *h)
{ (void)a; (void)h; return UACPI_STATUS_NOT_FOUND; }
void uacpi_kernel_pci_device_close(uacpi_handle h) { (void)h; }
#define NO_PCI(n) \
uacpi_status uacpi_kernel_pci_read##n(uacpi_handle h, uacpi_size o, uacpi_u##n *v) \
{ (void)h; (void)o; (void)v; return UACPI_STATUS_UNIMPLEMENTED; } \
uacpi_status uacpi_kernel_pci_write##n(uacpi_handle h, uacpi_size o, uacpi_u##n v) \
{ (void)h; (void)o; (void)v; return UACPI_STATUS_UNIMPLEMENTED; }
NO_PCI(8) NO_PCI(16) NO_PCI(32)

uacpi_status uacpi_kernel_io_map(uacpi_io_addr base, uacpi_size n, uacpi_handle *h)
{ (void)n; *h = (void *)(uintptr_t)base; return UACPI_STATUS_OK; }
void uacpi_kernel_io_unmap(uacpi_handle h) { (void)h; }
static uint8_t get(uint16_t port)
{
    if (port >= 0x600 && port < 0x608) return pm[port - 0x600];
    if (port >= 0x620 && port < 0x624) return gpe[port - 0x620];
    return 0;
}
static void put(uint16_t port, uint8_t value)
{
    if (port == 0xb2 && value == 0xa0) pm[4] |= 1;
    else if (port == 0x600 || port == 0x601) pm[port - 0x600] &= ~value; /* write one to clear */
    else if (port > 0x601 && port < 0x608) pm[port - 0x600] = value;
    else if (port == 0x620 || port == 0x621) gpe[port - 0x620] &= ~value;
    else if (port > 0x621 && port < 0x624) gpe[port - 0x620] = value;
}
#define IO(n) \
uacpi_status uacpi_kernel_io_read##n(uacpi_handle h, uacpi_size o, uacpi_u##n *v) \
{ *v = 0; for (int i = 0; i < n / 8; i++) *v |= (uacpi_u##n)((uint64_t)get((uintptr_t)h + o + i) << (8 * i)); \
  return UACPI_STATUS_OK; } \
uacpi_status uacpi_kernel_io_write##n(uacpi_handle h, uacpi_size o, uacpi_u##n v) \
{ for (int i = 0; i < n / 8; i++) put((uintptr_t)h + o + i, (uint8_t)((uint64_t)v >> (8 * i))); \
  return UACPI_STATUS_OK; }
IO(8) IO(16) IO(32)
uacpi_status uacpi_kernel_handle_firmware_request(uacpi_firmware_request *r)
{ (void)r; return UACPI_STATUS_UNIMPLEMENTED; }
uacpi_status uacpi_kernel_install_interrupt_handler(uacpi_u32 irq, uacpi_interrupt_handler fn,
                                                    uacpi_handle ctx, uacpi_handle *h)
{ assert(irq == 9); sci = fn; sci_ctx = ctx; *h = (void *)1; return UACPI_STATUS_OK; }
uacpi_status uacpi_kernel_uninstall_interrupt_handler(uacpi_interrupt_handler fn, uacpi_handle h)
{ (void)fn; (void)h; sci = NULL; return UACPI_STATUS_OK; }
uacpi_handle uacpi_kernel_create_work_item(void) { return (uacpi_handle)1; }
void uacpi_kernel_free_work_item(uacpi_handle h) { (void)h; }
void uacpi_kernel_schedule_work(uacpi_work_type t, uacpi_handle h, uacpi_work_handler fn, uacpi_handle ctx)
{ (void)t; (void)h; assert(queued < 32); queue[queued].run = fn; queue[queued++].ctx = ctx; }
static void work(void)
{
    for (unsigned i = 0; i < queued; i++) queue[i].run(queue[i].ctx);
    queued = 0;
}
uacpi_status uacpi_kernel_wait_for_work_completion(void) { work(); return UACPI_STATUS_OK; }
uacpi_u8 anyos_pad_bus_supported(uacpi_u8 s, uacpi_u8 f) { (void)s; (void)f; return 0; }
uacpi_bool anyos_pad_gpio_regions(const uacpi_u64 r[4][2]) { (void)r; return 0; }
uacpi_bool anyos_pad_amd_platform(void) { return 0; }

/* The line is asserted while an enabled event is pending. */
static void deliver(void)
{
    assert(connected && sci);
    for (int i = 0; i < 8; i++) {
        int fixed = (pm[0] & pm[2]) | (pm[1] & pm[3]);
        int general = (gpe[0] & gpe[2]) | (gpe[1] & gpe[3]);
        if (!fixed && !general) break;
        assert(i < 7 && sci(sci_ctx) == UACPI_INTERRUPT_HANDLED);
    }
    work();
}
static void controller(uint8_t number)
{
    waiting[queries++] = number;
    gpe[0] |= 1 << 6;
    deliver();
}
static void expect(uint32_t kind, uint32_t value)
{
    if (events != 1 || seen[0].kind != kind || seen[0].value != value) {
        fprintf(stderr, "expected %u/%#x, got %u events\n", kind, value, events);
        for (unsigned i = 0; i < events; i++) fprintf(stderr, "  %u/%#x\n", seen[i].kind, seen[i].value);
        abort();
    }
    events = 0;
}

/* The controller announces `number` with this value. */
static void intel(uint8_t number, uint8_t value)
{
    ec[0x22] = value;
    controller(number);
}
static void expect_key(uint32_t code)
{
    if (pressed != 1 || keys[0] != code || events) {
        fprintf(stderr, "expected key %#x, got %u keys (%#x) and %u events\n", code, pressed, keys[0], events);
        abort();
    }
    pressed = 0;
}
static uint64_t named(const char *path)
{
    uacpi_u64 value;
    assert(uacpi_eval_simple_integer(UACPI_NULL, path, &value) == UACPI_STATUS_OK);
    return value;
}
static void set(const char *method, uint64_t value)
{
    uacpi_namespace_node *node;
    assert(uacpi_namespace_node_find(UACPI_NULL, "\\_SB.HIDD", &node) == UACPI_STATUS_OK);
    assert(event_call(node, method, 1, value, 0, UACPI_NULL) == UACPI_STATUS_OK);
}
/* Intel's two interfaces for buttons */
static void intel_buttons(void)
{
    /* Switched on with _DSM where it offers that, and with methods otherwise. */
    assert(named("\\_SB.HIDD.ON") == 1 && named("\\_SB.HIDD.ARR") == 0x1f);
    assert(named("\\_SB.HIDD.LODS") == 1 && named("\\_SB.VBTN.LODS") == 1);
    static const struct { uint8_t key; uint32_t event, code; } table[] = {
        {8, EVENT_WIRELESS, 0}, {9, EVENT_POWER_BUTTON, 0}, {11, EVENT_SLEEP_BUTTON, 0},
        {19, EVENT_BRIGHTNESS_UP, 0}, {20, EVENT_BRIGHTNESS_DOWN, 0},
        {3, 0, 0x45}, {4, 0, 0x147}, {5, 0, 0x14f}, {6, 0, 0x149}, {7, 0, 0x151},
        {16, 0, 0x120}, {17, 0, 0x130}, {18, 0, 0x12e},
    };
    for (unsigned i = 0; i < sizeof table / sizeof *table; i++) {
        intel(0x41, table[i].key);
        if (!table[i].event) { expect_key(table[i].code); continue; }
        assert(!pressed && events == 1 && seen[0].kind == table[i].event);
        events = 0;
    }
    intel(0x41, 0); /* nothing pressed */
    assert(!events && !pressed);
    intel(0x41, 13); /* has two meanings */
    expect(EVENT_UNKNOWN, 13);
    /* Separate buttons on both devices. Releases and the position of a
     * convertible do nothing. 0x86 is no brightness key here. */
    static const uint8_t silent[] = {0xc3, 0xc5, 0xc7, 0xc8, 0xc9, 0xca, 0xcb, 0xcc, 0xcd, 0xcf, 0x86};
    for (unsigned i = 0; i < sizeof silent; i++) {
        intel(0x40, silent[i]);
        intel(0x42, silent[i]);
        assert(!events && !pressed);
    }
    for (uint8_t query = 0x40; query <= 0x42; query += 2) {
        intel(query, 0xc2);
        expect_key(0x15b);
        intel(query, 0xc4);
        expect_key(0x130);
        intel(query, 0xc6);
        expect_key(0x12e);
    }
    intel(0x40, 0xce);
    expect(EVENT_POWER_BUTTON, 0);
    intel(0x42, 0xc0);
    expect(EVENT_POWER_BUTTON, 0);
    intel(0x42, 0xce); /* the number of the other device */
    assert(!events && !pressed);

    /* After sleep everything is switched on again. */
    set("SETO", 0);
    intel_keys_start();
    assert(named("\\_SB.HIDD.ON") == 1 && named("\\_SB.VBTN.LODS") == 2);
    /* Without separate buttons only power is taken from them. */
    set("SETC", 0);
    intel_keys_start();
    intel(0x40, 0xc4);
    assert(!events && !pressed);
    intel(0x40, 0xce);
    expect(EVENT_POWER_BUTTON, 0);
    /* Older firmware without _DSM functions: the methods alone */
    intel_keys.functions = 0;
    assert(hid_write(HID_ENABLE, "HDSM", 1) && named("\\_SB.HIDD.ON") == 0x11);
    intel(0x41, 17);
    expect_key(0x130);
    /* An unknown mode is left alone. */
    set("SETM", 1);
    intel_keys_start();
    assert(!intel_keys.filter_on);
    intel(0x41, 17);
    intel(0x40, 0xce);
    assert(!events && !pressed);
}

/* A computer with the firmware from this file */
static void load(const char *path)
{
    FILE *in = fopen(path, "rb");
    assert(in);
    dsdt_len = fread(dsdt, 1, sizeof dsdt, in);
    fclose(in);
    memcpy(rsdp.signature, "RSD PTR ", 8);
    rsdp.revision = 2;
    rsdp.length = sizeof rsdp;
    rsdp.xsdt_addr = 0x2000;
    checksum(&rsdp, 20, 8);
    checksum(&rsdp, sizeof rsdp, 32);
    memcpy(xsdt.hdr.signature, "XSDT", 4);
    xsdt.hdr.revision = 1;
    xsdt.hdr.length = 44;
    uint64_t at = 0x3000;
    memcpy(xsdt.entry, &at, 8);
    checksum(&xsdt, 44, 9);
    memcpy(fadt.hdr.signature, "FACP", 4);
    fadt.hdr.length = sizeof fadt;
    fadt.hdr.revision = 4;
    fadt.x_dsdt = 0x4000;
    fadt.sci_int = 9;
    fadt.smi_cmd = 0xb2;
    fadt.acpi_enable = 0xa0;
    fadt.pm1a_evt_blk = 0x600;
    fadt.pm1_evt_len = 4;
    fadt.pm1a_cnt_blk = 0x604;
    fadt.pm1_cnt_len = 2;
    fadt.gpe0_blk = 0x620;
    fadt.gpe0_blk_len = 4;
    checksum(&fadt, sizeof fadt, 9);
    ec[0x21] = 1;
}

#ifndef WMI_TEST
int main(int argc, char **argv)
{
    assert(argc == 2);
    load(argv[1]);

    uacpi_u32 found;
    anyos_request_power();
    assert(anyos_firmware_discover(NULL, 0, &found, NULL) == UACPI_STATUS_OK);
    assert(!(pm[4] & 1)); /* looking alone takes nothing over */
    assert(!anyos_power_none()); /* not searched yet */
    assert(anyos_power_init(read_ec, write_ec));
    assert(!anyos_power_none());
    assert(anyos_events_start() == 1);
    assert(pm[4] & 1);
    assert(anyos_lid_state() == 2);
    /* lid, ThinkPad keys, no IdeaPad (switched off), panel, controller, Intel */
    assert((anyos_events_summary() & 0xff) == (1 | 2 | 8 | 16 | 32 | 64));
    uacpi_u64 mask;
    assert(uacpi_eval_simple_integer(UACPI_NULL, "\\_SB.EC0.HKEY.MASK", &mask) == UACPI_STATUS_OK);
    assert(mask == 0x0800801A);
    assert(!events);

    pm[1] |= 1; /* power button in the fixed registers */
    deliver();
    expect(EVENT_POWER_BUTTON, 0);
    gpe[0] |= 1 << 5; /* and as a device behind a general event */
    deliver();
    expect(EVENT_POWER_BUTTON, 0);
    controller(0x14);
    expect(EVENT_BRIGHTNESS_UP, 0x1010);
    controller(0x15); /* reported twice, the kernel drops the second */
    assert(events == 2 && seen[0].kind == EVENT_BRIGHTNESS_DOWN && seen[1].kind == EVENT_BRIGHTNESS_DOWN);
    events = 0;
    controller(0x6a);
    expect(EVENT_MIC_MUTE, 0x101b);
    controller(0x26);
    expect(EVENT_ADAPTER, 0);
    /* The firmware allows fewer speeds, then even fewer, then all again. */
    assert(!anyos_speed_limit());
    static const uacpi_u32 allowed[] = {0x1a00, 0x1200, 0};
    for (unsigned i = 0; i < 3; i++) {
        controller(0x30 + i);
        expect(EVENT_SPEEDS, 0);
        assert(anyos_speed_limit() == allowed[i]);
    }
    ec[0x21] = 0;
    controller(0x2a);
    expect(EVENT_LID, 0);
    ec[0x21] = 1;
    controller(0x2a);
    expect(EVENT_LID, 1);
    waiting[queries++] = 0x14; /* several at once behind one interrupt */
    waiting[queries++] = 0x6a;
    controller(0x99); /* and one without a method */
    assert(events == 2 && !queries);
    events = 0;
    /* Every event was counted with its source: the button in the fixed
     * registers, the one behind event 5 and the controller behind event 6. */
    assert(buttons[0] == 1 && !buttons[1] && sources[5] == 1 && sources[6] == 10);
    assert(handler_kinds[5] >> 1 == 1 && handler_kinds[6] == (2 << 1 | 1));

    intel_buttons();

    assert(event_bus.levels == 5 && anyos_panel_level() == 50);
    assert(anyos_panel_set(80) && anyos_panel_level() == 75);
    assert(anyos_panel_set(0) && anyos_panel_level() == 10);
    assert(anyos_panel_set(100) && anyos_panel_level() == 100);
    uacpi_state_reset();

    /* A search that never took place says nothing. */
    memset(&power_bus, 0, sizeof power_bus);
    assert(!anyos_power_init(read_ec, write_ec) && !anyos_power_none());
    /* A computer whose firmware names no devices at all */
    struct acpi_sdt_hdr empty = {.signature = "DSDT", .length = sizeof empty, .revision = 2};
    checksum(&empty, sizeof empty, 9);
    memcpy(dsdt, &empty, dsdt_len = sizeof empty);
    anyos_request_power();
    assert(anyos_firmware_discover(NULL, 0, &found, NULL) == UACPI_STATUS_OK);
    assert(!anyos_power_none());
    assert(!anyos_power_init(read_ec, write_ec) && anyos_power_none());
    uacpi_state_reset();
    puts("PASS power button, controller queries, lid, adapter, allowed speeds, ThinkPad keys, Intel buttons and brightness");
    return 0;
}
#endif
