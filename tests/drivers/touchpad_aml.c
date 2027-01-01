// Exercise production uACPI discovery with synthetic firmware and
// emulated SystemMemory operation regions for GPIO and power control.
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
static struct {
    struct acpi_sdt_hdr hdr;
    uint8_t entries[24];
} xsdt;
static uint8_t dsdt[4096], ssdt[4096], powered, gpio_select;
static uacpi_bool gpio_registered, cnl;
/* A late SSDT that fails during module-level AML execution. The Divide
   operands are One, Zero and two NullName targets. */
static struct {
    struct acpi_sdt_hdr hdr;
    uint8_t aml[5];
} __attribute__((packed)) broken_ssdt;
static size_t dsdt_len, ssdt_len;
static uacpi_bool namespace_failure_logged;

static void checksum(void *table, size_t size, size_t offset)
{
    uint8_t *bytes = table;
    bytes[offset] = 0;
    for (size_t i = 0; i < size; i++)
        if (i != offset) bytes[offset] -= bytes[i];
}

static size_t load_table(const char *path, uint8_t *target)
{
    FILE *in = fopen(path, "rb");
    assert(in);
    size_t len = fread(target, 1, 4096, in);
    assert(len < 4096 && len >= 36 && feof(in));
    fclose(in);
    return len;
}

static void tables(int mode, int ssdt_count)
{
    memset(&rsdp, 0, sizeof rsdp);
    memset(&fadt, 0, sizeof fadt);
    memset(&xsdt, 0, sizeof xsdt);
    const uint8_t name[] = {8, 'D', 'M', 'O', 'D'};
    size_t i;
    for (i = 36; i + sizeof name < dsdt_len; i++)
        if (!memcmp(dsdt + i, name, sizeof name)) break;
    assert(i + sizeof name < dsdt_len);
    dsdt[i + sizeof name] = mode;
    checksum(dsdt, dsdt_len, 9);
    memcpy(rsdp.signature, "RSD PTR ", 8);
    rsdp.revision = 2;
    rsdp.length = sizeof rsdp;
    rsdp.xsdt_addr = 0x2000;
    checksum(&rsdp, 20, 8);
    checksum(&rsdp, sizeof rsdp, 32);
    memcpy(xsdt.hdr.signature, "XSDT", 4);
    xsdt.hdr.revision = 1;
    xsdt.hdr.length = 36 + (1 + ssdt_count) * 8;
    uint64_t fadt_phys = 0x3000, ssdt_phys = 0x5000, broken_phys = 0x6000;
    memcpy(xsdt.entries, &fadt_phys, 8);
    memcpy(xsdt.entries + 8, &ssdt_phys, 8);
    memcpy(xsdt.entries + 16, &broken_phys, 8);
    memset(&broken_ssdt, 0, sizeof broken_ssdt);
    memcpy(broken_ssdt.hdr.signature, "SSDT", 4);
    broken_ssdt.hdr.length = sizeof broken_ssdt;
    broken_ssdt.hdr.revision = 2;
    const uint8_t failing_aml[] = {0x78, 0x01, 0x00, 0x00, 0x00};
    memcpy(broken_ssdt.aml, failing_aml, sizeof failing_aml);
    checksum(&broken_ssdt, sizeof broken_ssdt, 9);
    checksum(&xsdt, xsdt.hdr.length, 9);
    memcpy(fadt.hdr.signature, "FACP", 4);
    fadt.hdr.length = sizeof fadt;
    fadt.hdr.revision = 6;
    fadt.x_dsdt = 0x4000;
    fadt.flags = ACPI_HW_REDUCED_ACPI;
    checksum(&fadt, sizeof fadt, 9);
    powered = 0;
    namespace_failure_logged = UACPI_FALSE;
    gpio_select = mode != 0;
    gpio_registered = UACPI_FALSE;
}

uacpi_status uacpi_kernel_get_rsdp(uacpi_phys_addr *out) { *out = 0x1000; return UACPI_STATUS_OK; }
void *uacpi_kernel_map(uacpi_phys_addr address, uacpi_size length)
{
    const struct { uint64_t address; size_t length; void *data; } regions[] = {
        {0x1000, sizeof rsdp, &rsdp}, {0x2000, sizeof xsdt, &xsdt},
        {0x3000, sizeof fadt, &fadt}, {0x4000, dsdt_len, dsdt},
        {0x5000, ssdt_len, ssdt}, {0x90000000, 1, &powered},
        {0x6000, sizeof broken_ssdt, &broken_ssdt},
        {0xFD6E0000, gpio_registered ? 1 : 0, &gpio_select},
    };
    for (size_t i = 0; i < sizeof regions / sizeof regions[0]; i++) {
        if (address < regions[i].address) continue;
        uint64_t offset = address - regions[i].address;
        if (offset <= regions[i].length && length <= regions[i].length - offset)
            return (uint8_t *)regions[i].data + offset;
    }
    return UACPI_MAP_FAILED;
}
void uacpi_kernel_unmap(void *p, uacpi_size length) { (void)p; (void)length; }
void uacpi_kernel_log(uacpi_log_level level, const char *message)
{
    if (level == UACPI_LOG_ERROR && strstr(message, "I2C-HID: AML namespace load failed"))
        namespace_failure_logged = UACPI_TRUE;
    fputs(message, stderr);
}
void *uacpi_kernel_alloc(uacpi_size size) { return malloc(size); }
void uacpi_kernel_free(void *p) { free(p); }
uacpi_u64 uacpi_kernel_get_nanoseconds_since_boot(void)
{
    struct timespec time;
    assert(!clock_gettime(CLOCK_MONOTONIC, &time));
    return (uint64_t)time.tv_sec * 1000000000 + time.tv_nsec;
}
void uacpi_kernel_stall(uacpi_u8 us) { (void)us; }
void uacpi_kernel_sleep(uacpi_u64 ms) { (void)ms; }
uacpi_handle uacpi_kernel_create_semaphore(uacpi_u32 count)
{
    uint32_t *value = malloc(sizeof *value);
    if (value) *value = count;
    return value;
}
void uacpi_kernel_free_semaphore(uacpi_handle sem) { free(sem); }
uacpi_status uacpi_kernel_wait_for_semaphore(uacpi_handle sem, uacpi_u16 timeout)
{
    (void)timeout;
    uint32_t *value = sem;
    if (!*value) return UACPI_STATUS_TIMEOUT;
    --*value;
    return UACPI_STATUS_OK;
}
void uacpi_kernel_signal_semaphore(uacpi_handle sem) { ++*(uint32_t *)sem; }
uacpi_thread_id uacpi_kernel_get_thread_id(void) { return (uacpi_thread_id)1; }
uacpi_interrupt_state uacpi_kernel_disable_interrupts(void) { return 0; }
void uacpi_kernel_restore_interrupts(uacpi_interrupt_state s) { (void)s; }
uacpi_handle uacpi_kernel_create_spinlock(void) { return uacpi_kernel_create_semaphore(1); }
void uacpi_kernel_free_spinlock(uacpi_handle h) { uacpi_kernel_free_semaphore(h); }
uacpi_cpu_flags uacpi_kernel_lock_spinlock(uacpi_handle h)
{
    assert(uacpi_kernel_wait_for_semaphore(h, 0) == UACPI_STATUS_OK);
    return 0;
}
void uacpi_kernel_unlock_spinlock(uacpi_handle h, uacpi_cpu_flags f)
{ (void)f; uacpi_kernel_signal_semaphore(h); }
uacpi_status uacpi_kernel_pci_device_open(uacpi_pci_address address, uacpi_handle *h)
{ (void)address; (void)h; return UACPI_STATUS_NOT_FOUND; }
void uacpi_kernel_pci_device_close(uacpi_handle h) { (void)h; }
uacpi_status uacpi_kernel_io_map(uacpi_io_addr base, uacpi_size len, uacpi_handle *h)
{ (void)base; (void)len; (void)h; return UACPI_STATUS_UNIMPLEMENTED; }
void uacpi_kernel_io_unmap(uacpi_handle h) { (void)h; }
#define UNSUPPORTED_RW(bus, n) \
uacpi_status uacpi_kernel_##bus##_read##n(uacpi_handle h, uacpi_size o, uacpi_u##n *v) \
{ (void)h; (void)o; (void)v; return UACPI_STATUS_UNIMPLEMENTED; } \
uacpi_status uacpi_kernel_##bus##_write##n(uacpi_handle h, uacpi_size o, uacpi_u##n v) \
{ (void)h; (void)o; (void)v; return UACPI_STATUS_UNIMPLEMENTED; }
UNSUPPORTED_RW(pci, 8)
UNSUPPORTED_RW(pci, 16)
UNSUPPORTED_RW(pci, 32)
UNSUPPORTED_RW(io, 8)
UNSUPPORTED_RW(io, 16)
UNSUPPORTED_RW(io, 32)
uacpi_status uacpi_kernel_handle_firmware_request(uacpi_firmware_request *r)
{ (void)r; return UACPI_STATUS_UNIMPLEMENTED; }
uacpi_status uacpi_kernel_install_interrupt_handler(uacpi_u32 irq, uacpi_interrupt_handler fn, uacpi_handle ctx, uacpi_handle *h)
{ (void)irq; (void)fn; (void)ctx; (void)h; return UACPI_STATUS_UNIMPLEMENTED; }
uacpi_status uacpi_kernel_uninstall_interrupt_handler(uacpi_interrupt_handler fn, uacpi_handle h)
{ (void)fn; (void)h; return UACPI_STATUS_OK; }
uacpi_handle uacpi_kernel_create_work_item(void) { return (uacpi_handle)1; }
void uacpi_kernel_free_work_item(uacpi_handle h) { (void)h; }
void uacpi_kernel_schedule_work(uacpi_work_type type, uacpi_handle h, uacpi_work_handler fn, uacpi_handle ctx)
{ (void)type; (void)h; fn(ctx); }
uacpi_status uacpi_kernel_wait_for_work_completion(void) { return UACPI_STATUS_OK; }
uacpi_u8 anyos_pad_bus_supported(uacpi_u8 slot, uacpi_u8 function)
{ return slot == 21 && function <= 1; }

uacpi_bool anyos_pad_gpio_regions(const uacpi_u64 regions[GPIO_WINDOWS][2])
{
    const uacpi_u64 expected[][2] = {
        {0xFD6E0000, 0x10000}, {0xFD6D0000, 0x10000},
        {0xFD6B0000, 0x10000}, {cnl ? 0 : 0xFD6A0000, cnl ? 0 : 0x10000}, {0, 0},
    };
    assert(!gpio_registered);
    assert(!memcmp(regions, expected, sizeof expected));
    gpio_registered = UACPI_TRUE;
    return UACPI_TRUE;
}

static void verify_enabled(int mode, uint8_t address, uint16_t descriptor_value,
                           const char *controller)
{
    struct pad_info info = {0};
    uacpi_u32 found = 0;
    tables(mode, 1);
    uint8_t offer = 0xff;
    assert(anyos_firmware_discover(&info, 1, &found, &offer) == UACPI_STATUS_OK);
    assert(offer == (mode ? 2 : 1));
    assert(found);
    assert(info.slot == 21 && info.function == 0);
    assert(info.hz == 400000 && info.address == address && info.descriptor == descriptor_value);
    assert(info.gpio && info.pin == 32 && info.gsi == 30 && info.shared_parent);
    assert(!memcmp(info.controller, controller, 8));
    assert(info.regions[0][0] == 0xFD6E0000 && info.regions[3][1] == (cnl ? 0 : 0x10000));
    assert(powered == 0x81);
    assert(gpio_registered);
}

static void verify_polled(uint8_t address, uint16_t descriptor_value)
{
    struct pad_info info = {0};
    uacpi_u32 found = 0;
    tables(1, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.poll && !info.gpio && !info.pin && !info.gsi && !info.regions[0][0]);
    assert(info.slot == 21 && info.function == 0 && info.hz == 400000);
    assert(info.address == address && info.descriptor == descriptor_value);
    assert(powered & 0x80); // the touchpad itself is on
}

static uacpi_bool amd_host;
uacpi_bool anyos_pad_amd_platform(void) { return amd_host; }

static void verify_amd(void)
{
    struct pad_info info = {0};
    uacpi_u32 found = 0;
    tables(1, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && !found);
    amd_host = 1;
    tables(1, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(!info.arbitrated);
    assert(info.amd_base == 0xfedc3000 && info.address == 0x2c);
    assert(info.descriptor == 0x1234 && info.hz == 400000 && !info.gpio && info.gsi == 25);
    tables(0, 1); // Address changed by _PS0.
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_AML_INVALID_RESOURCE && !found);
    size_t i;
    for (i = 36; i + 8 < ssdt_len && memcmp(ssdt + i, "AMDI0010", 8); ++i) {}
    assert(i + 8 < ssdt_len);
    ssdt[i + 5] = '5'; // AMDI0510
    checksum(ssdt, ssdt_len, 9);
    tables(1, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    ssdt[i + 5] = '0';
    ssdt[i + 7] = '9'; // Firmware arbitrated bus.
    checksum(ssdt, ssdt_len, 9);
    tables(1, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.arbitrated && !info.gpio);
    tables(0xff, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.arbitrated && info.gpio && info.pin == 67 && !info.gsi);
    assert(!memcmp(info.controller, "AMDI0030", 8));
    assert(info.regions[0][0] == 0xfed81500 && info.regions[0][1] == 0x300);
    assert(!info.active_high);
    size_t gpio, polarity;
    for (gpio = 36; gpio + 8 < ssdt_len && memcmp(ssdt + gpio, "AMDI0030", 8); ++gpio) {}
    for (polarity = 36; polarity + 5 < ssdt_len && memcmp(ssdt + polarity, "POLR", 4); ++polarity) {}
    assert(gpio + 8 < ssdt_len && polarity + 5 < ssdt_len && !ssdt[polarity + 4]);
    ssdt[gpio + 7] = '1';
    ssdt[polarity + 4] = 1;
    checksum(ssdt, ssdt_len, 9);
    tables(0xff, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.active_high && info.arbitrated && info.gpio && info.pin == 67);
    assert(!memcmp(info.controller, "AMDI0031", 8));
    size_t window;
    for (window = 36; window + 8 < ssdt_len &&
        memcmp(ssdt + window, "\x00\x15\xd8\xfe\x00\x03\x00\x00", 8); ++window) {}
    assert(window + 8 < ssdt_len);
    ssdt[window + 5] = 4;
    checksum(ssdt, ssdt_len, 9);
    tables(0xff, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.regions[0][1] == 0x400 && info.pin == 67 && info.active_high);
    ssdt[polarity + 4] = 0xff; // _PS0 switches the reported polarity.
    checksum(ssdt, ssdt_len, 9);
    tables(0xff, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_AML_INVALID_RESOURCE && !found);
    ssdt[polarity + 4] = 0;
    ssdt[gpio + 7] = '2'; // Do not infer the register layout of unknown devices.
    checksum(ssdt, ssdt_len, 9);
    tables(0xff, 1);
    memset(&info, 0, sizeof info);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.poll && !info.gpio && !info.pin && !info.regions[0][0]);
    ssdt[gpio + 7] = '0';
    ssdt[i + 7] = '0';
    for (i = 36; i + 4 < ssdt_len && memcmp(ssdt + i, "\x00\x30\xdc\xfe", 4); ++i) {}
    assert(i + 4 < ssdt_len);
    ssdt[i] = 1; // Misaligned MMIO.
    checksum(ssdt, ssdt_len, 9);
    tables(1, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && !found);
    amd_host = 0;
}

/* Several devices at two controllers. Two of them do not work. */
static void verify_several(void)
{
    struct pad_info info[4] = {0};
    uacpi_u32 found = 0;
    tables(1, 1);
    assert(anyos_firmware_discover(info, 4, &found, NULL) == UACPI_STATUS_OK);
    assert(!(powered & 0x40)); // Unknown _DEP must prevent this device's _PS0.
    assert(found == 2);
    for (unsigned i = 0; i < found; ++i) {
        struct pad_info *d = &info[i];
        assert(d->slot == 21 && d->function == 1);
        if (d->address == 0x10) // touchscreen, asked at intervals
            assert(d->hz == 400000 && d->poll && !d->gpio && d->descriptor == 1);
        else
            assert(d->address == 0x28 && d->hz == 100000 && d->gsi == 0x21 && d->descriptor == 0x21);
    }
    assert(info[0].address != info[1].address);
    // No more than there is room for
    tables(1, 1);
    assert(anyos_firmware_discover(info, 1, &found, NULL) == UACPI_STATUS_OK && found == 1);
}

static void verify_limit(void)
{
    const unsigned capacities[] = {0, 1, 7, 8, 9};
    struct pad_info info[10], untouched;
    memset(&untouched, 0xa5, sizeof untouched);
    for (unsigned i = 0; i < sizeof capacities / sizeof *capacities; ++i) {
        unsigned capacity = capacities[i], expected = capacity < 8 ? capacity : 8;
        memset(info, 0xa5, sizeof info);
        uacpi_u32 found = 99;
        tables(1, 1);
        assert(anyos_firmware_discover(info, capacity, &found, NULL) == UACPI_STATUS_OK);
        assert(found == expected);
        if (!capacity) assert(!powered && !gpio_registered);
        for (unsigned j = 0; j < found; ++j) {
            assert(info[j].address >= 0x30 && info[j].address <= 0x38);
            for (unsigned k = 0; k < j; ++k)
                assert(info[j].address != info[k].address);
        }
        for (unsigned j = found; j < 10; ++j)
            assert(!memcmp(&info[j], &untouched, sizeof untouched));
    }
}

/* Without HID there is no descriptor to ask for. HID goes first. */
static void verify_elan(void)
{
    struct pad_info info[4] = {0};
    uacpi_u32 found = 0;
    tables(1, 1);
    assert(anyos_firmware_discover(info, 4, &found, NULL) == UACPI_STATUS_OK && found == 2);
    for (unsigned i = 0; i < found; ++i) {
        struct pad_info *d = &info[i];
        assert(d->slot == 21 && !d->function && d->hz == 400000 && d->gsi == 0x21 && !d->poll);
        if (d->address == 0x15) assert(d->elan && !d->descriptor);
        else assert(d->address == 0x16 && !d->elan && d->descriptor == 0x20);
    }
    assert(info[0].address != info[1].address);
}

int main(int argc, char **argv)
{
    assert(argc == 3 || argc == 7);
    dsdt_len = load_table(argv[1], dsdt);
    if (argc == 7) {
        ssdt_len = load_table(argv[3], ssdt);
        verify_amd();
        ssdt_len = load_table(argv[4], ssdt);
        verify_several();
        ssdt_len = load_table(argv[5], ssdt);
        verify_limit();
        ssdt_len = load_table(argv[6], ssdt);
        verify_elan();
    }
    ssdt_len = load_table(argv[2], ssdt);
    tables(0xff, 1);
    uint8_t offer = 0xff;
    uacpi_u32 detected = 1;
    assert(anyos_firmware_discover(NULL, 0, &detected, &offer) == UACPI_STATUS_OK);
    assert(offer == 0 && !detected && !powered && !gpio_registered);
    assert(anyos_keyboard_result() != 1);
    tables(1, 1);
    assert(anyos_firmware_discover(NULL, 0, &detected, &offer) == UACPI_STATUS_OK);
    assert(offer == 2 && !detected && !powered && !gpio_registered);
    assert(anyos_keyboard_result() == 1);
    size_t disabled;
    for (disabled = 36; disabled + 5 < dsdt_len &&
         memcmp(dsdt + disabled, "\x08" "KDIS", 5); ++disabled) {}
    assert(disabled + 5 < dsdt_len && dsdt[disabled + 5] == 0);
    dsdt[disabled + 5] = 1;
    tables(1, 1);
    assert(anyos_firmware_discover(NULL, 0, &detected, NULL) == UACPI_STATUS_OK);
    assert(anyos_keyboard_result() != 1);
    dsdt[disabled + 5] = 0;
    tables(0, 1);
    assert(anyos_firmware_discover(NULL, 0, &detected, NULL) == UACPI_STATUS_OK);
    assert(anyos_keyboard_result() != 1);
    verify_enabled(1, 0x2c, 0x1234, "INTC1055");
    verify_enabled(0, 0x2d, 0x4321, "INTC1055");
    // Exercise the distinct four-window Alder Lake-N GPIO controller
    // through the same dynamically evaluated firmware resources.
    size_t hid;
    for (hid = 36; hid + 8 < dsdt_len && memcmp(dsdt + hid, "INTC1055", 8); ++hid) {}
    assert(hid + 8 < dsdt_len);
    dsdt[hid + 7] = '7';
    verify_enabled(1, 0x2c, 0x1234, "INTC1057");
    verify_enabled(0, 0x2d, 0x4321, "INTC1057");
    // Nobody has checked the pins of INTC1056 here. The touchpad is offered
    // without its interrupt, and the pin controller is not powered or used.
    dsdt[hid + 7] = '6';
    verify_polled(0x2c, 0x1234);
    dsdt[hid + 7] = '5';
    // Exercise both controllers through the same dynamic HID-over-I2C SSDT.
    size_t i;
    for (i = 36; i + 5 < dsdt_len && memcmp(dsdt + i, "\x08" "CMOD", 5); ++i) {}
    assert(i + 5 < dsdt_len);
    cnl = 1;
    dsdt[i + 5] = 1;
    verify_enabled(1, 0x2c, 0x1234, "INT34BB");
    dsdt[i + 5] = 0xff; // INT34BB with a Tiger Lake window layout
    tables(1, 1);
    detected = 1;
    struct pad_info invalid = {0};
    // Unexpected windows are not opened, so the touchpad's _INI fails.
    assert(anyos_firmware_discover(&invalid, 1, &detected, NULL) == UACPI_STATUS_OK && !detected);
    assert(!gpio_registered && !powered);
    cnl = 0;
    dsdt[i + 5] = 0;
    struct pad_info info = {0};
    uacpi_u32 found = 1;
    tables(0xff, 1);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && !found);
    assert(!powered);
    tables(1, 0);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && !found);
    assert(!powered);
    tables(1, 2);
    found = UACPI_TRUE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) != UACPI_STATUS_OK && !found);
    assert(!powered && !gpio_registered && namespace_failure_logged);
    tables(1, 2);
    // Index(One, Zero, NullName) requires a String, Buffer or Package.
    // An unrelated SSDT evaluation error must not hide the valid touchpad.
    const uint8_t incompatible_aml[] = {0x88, 0x01, 0x00, 0x00, 0xa3};
    memcpy(broken_ssdt.aml, incompatible_aml, sizeof incompatible_aml);
    checksum(&broken_ssdt, sizeof broken_ssdt, 9);
    found = UACPI_FALSE;
    memset(&info, 0, sizeof info);
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.address == 0x2c && info.descriptor == 0x1234 && powered == 0x81);
    assert(gpio_registered && !namespace_failure_logged);

    // The real notebook fails because an SSDT accesses a blocked MMIO
    // operation region. LNot(BERR) forces a read of the unmapped field.
    tables(1, 2);
    const uint8_t blocked_read[] = {0x92, 'B', 'E', 'R', 'R'};
    memcpy(broken_ssdt.aml, blocked_read, sizeof blocked_read);
    checksum(&broken_ssdt, sizeof broken_ssdt, 9);
    found = UACPI_FALSE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.address == 0x2c && info.descriptor == 0x1234 && powered == 0x81);

    // Continue loading later valid SSDTs after the tolerated failure.
    tables(1, 2);
    memcpy(broken_ssdt.aml, incompatible_aml, sizeof incompatible_aml);
    checksum(&broken_ssdt, sizeof broken_ssdt, 9);
    uint8_t entry[8];
    memcpy(entry, xsdt.entries + 8, sizeof entry);
    memcpy(xsdt.entries + 8, xsdt.entries + 16, sizeof entry);
    memcpy(xsdt.entries + 16, entry, sizeof entry);
    checksum(&xsdt, xsdt.hdr.length, 9);
    found = UACPI_FALSE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && found);
    assert(info.address == 0x2c && info.descriptor == 0x1234 && powered == 0x81);

    // A completely declared candidate can precede a tolerated failure in
    // its own SSDT. Quarantine that device before it can be powered.
    size_t original_ssdt_len = ssdt_len;
    assert(ssdt_len + sizeof incompatible_aml <= sizeof ssdt);
    memcpy(ssdt + ssdt_len, incompatible_aml, sizeof incompatible_aml);
    ssdt_len += sizeof incompatible_aml;
    uint32_t new_len = ssdt_len;
    memcpy(ssdt + 4, &new_len, sizeof new_len);
    checksum(ssdt, ssdt_len, 9);
    tables(1, 1);
    found = UACPI_TRUE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) == UACPI_STATUS_OK && !found);
    assert(!powered);
    ssdt_len = original_ssdt_len;
    new_len = ssdt_len;
    memcpy(ssdt + 4, &new_len, sizeof new_len);
    checksum(ssdt, ssdt_len, 9);

    // A D0 transition changes the candidate's I2C address when CHNG is set.
    // Degraded discovery must reject the changed tuple before publication.
    size_t change;
    for (change = 36; change + 5 < ssdt_len &&
         memcmp(ssdt + change, "\x08" "CHNG", 5); ++change) {}
    assert(change + 5 < ssdt_len && ssdt[change + 5] == 0);
    ssdt[change + 5] = 1;
    checksum(ssdt, ssdt_len, 9);
    tables(1, 2);
    memcpy(broken_ssdt.aml, incompatible_aml, sizeof incompatible_aml);
    checksum(&broken_ssdt, sizeof broken_ssdt, 9);
    found = UACPI_TRUE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) ==
           UACPI_STATUS_AML_INVALID_RESOURCE && !found);
    ssdt[change + 5] = 0;
    checksum(ssdt, ssdt_len, 9);

    // The same semantic error remains fatal in the DSDT.
    size_t original_dsdt_len = dsdt_len;
    assert(dsdt_len + sizeof incompatible_aml <= sizeof dsdt);
    memcpy(dsdt + dsdt_len, incompatible_aml, sizeof incompatible_aml);
    dsdt_len += sizeof incompatible_aml;
    new_len = dsdt_len;
    memcpy(dsdt + 4, &new_len, sizeof new_len);
    tables(1, 1);
    found = UACPI_TRUE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) ==
           UACPI_STATUS_AML_INCOMPATIBLE_OBJECT_TYPE && !found);
    assert(!powered && !gpio_registered && namespace_failure_logged);
    assert(anyos_keyboard_result() != 1);
    dsdt_len = original_dsdt_len;
    new_len = dsdt_len;
    memcpy(dsdt + 4, &new_len, sizeof new_len);
    checksum(dsdt, dsdt_len, 9);

    // A bad secondary-table checksum remains fatal.
    tables(1, 2);
    memcpy(broken_ssdt.aml, incompatible_aml, sizeof incompatible_aml);
    checksum(&broken_ssdt, sizeof broken_ssdt, 9);
    broken_ssdt.hdr.checksum ^= 1;
    found = UACPI_TRUE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) != UACPI_STATUS_OK && !found);
    assert(!powered && !gpio_registered);
    tables(1, 2);
    memcpy(broken_ssdt.hdr.signature, "PSDT", 4);
    memcpy(broken_ssdt.aml, incompatible_aml, sizeof incompatible_aml);
    checksum(&broken_ssdt, sizeof broken_ssdt, 9);
    found = UACPI_TRUE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) != UACPI_STATUS_OK && !found);
    assert(!powered && !gpio_registered && namespace_failure_logged);
    tables(1, 1);
    xsdt.hdr.checksum ^= 1;
    found = UACPI_TRUE;
    assert(anyos_firmware_discover(&info, 1, &found, NULL) != UACPI_STATUS_OK && !found);
    assert(!powered && !gpio_registered);
    puts("Dynamic AML discovery tests passed");
    return 0;
}
