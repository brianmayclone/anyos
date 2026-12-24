// SPDX-License-Identifier: MIT
// HKEY_LOCAL_MACHINE\HARDWARE. Windows builds this branch anew at every start.
// Here its keys are computed when they are read, so they always describe the
// processors and the firmware of this computer. Nobody can write to them.
#include "win32/smbios.h"
unsigned __stdcall GetSystemFirmwareTable(unsigned, unsigned, void *, unsigned);
unsigned __stdcall GetActiveProcessorCount(uint16_t);
#ifdef _M_IX86
static unsigned WxePowerQuery(unsigned level, void *in, unsigned in_size, void *out, unsigned size) {
    return wxe_call8(0x30f, level, U(in), in_size, U(out), size, 0, 0, 0);
}
#else
OS unsigned WxePowerQuery(unsigned, void *, unsigned, void *, unsigned);
#endif

enum { HARDWARE = 16, DESCRIPTION, COMPUTER, PROCESSORS, FIRMWARE, PROCESSOR, HARDWARE_TEXT = 128 };
static const struct { const Unit *name; uint8_t type, at; } firmware_values[] = {
    {L"BIOSVendor", 0, 4}, {L"BIOSVersion", 0, 5}, {L"BIOSReleaseDate", 0, 8},
    {L"SystemManufacturer", 1, 4}, {L"SystemProductName", 1, 5}, {L"SystemVersion", 1, 6},
    {L"SystemSKU", 1, 0x19}, {L"SystemFamily", 1, 0x1a},
    {L"BaseBoardManufacturer", 2, 4}, {L"BaseBoardProduct", 2, 5}, {L"BaseBoardVersion", 2, 6},
};
static const Unit *const processor_values[] = {L"~MHz", L"Identifier", L"ProcessorNameString", L"VendorIdentifier"};

static unsigned processor_count(void) {
    unsigned n = GetActiveProcessorCount(0xffff);
    return n ? n : 1;
}
static unsigned write_number(Unit *out, unsigned value) {
    Unit digits[10];
    unsigned n = 0, at = 0;
    do digits[n++] = (Unit)('0' + value % 10);
    while (value /= 10);
    while (n) out[at++] = digits[--n];
    out[at] = 0;
    return at;
}

// Which key of the branch a storage path names: 0 for a path outside of it,
// -1 for a key that is not there.
static int hardware_key(const Key *key) {
    static const Unit root[] = L"\\KHARDWARE", *const inner[] = {L"\\KDESCRIPTION", L"\\KSYSTEM"};
    if (key->root != MACHINE) return 0;
    const Unit *p = key->path + ROOT_UNITS + 10;
    for (unsigned i = 0; root[i]; ++i)
        if (*p++ != root[i]) return 0;
    if (*p && *p != '\\') return 0;
    int id = HARDWARE;
    for (; *p && id < COMPUTER; ++id) {
        const Unit *name = inner[id - HARDWARE];
        while (*name)
            if (*p++ != *name++) return -1;
        if (*p && *p != '\\') return -1;
    }
    if (!*p) return id;
    if (equal(p, L"\\KBIOS")) return FIRMWARE;
    static const Unit list[] = L"\\KCENTRALPROCESSOR";
    for (unsigned i = 0; list[i]; ++i)
        if (*p++ != list[i]) return -1;
    if (!*p) return PROCESSORS;
    if (*p++ != '\\' || *p++ != 'K' || !*p || (*p == '0' && p[1])) return -1;
    unsigned index = 0, count = processor_count();
    for (; *p; ++p) {
        if (*p < '0' || *p > '9') return -1;
        index = index * 10 + *p - '0';
        if (index >= count) return -1;
    }
    return PROCESSOR + (int)index;
}

// Entry `index` of a key, or NULL after the last.
static const Unit *hardware_entry(int system, int directory, unsigned index, Unit *digits) {
    if (!directory) {
        if (system == COMPUTER) return index ? NULL : L"Identifier";
        if (system == FIRMWARE)
            return index < sizeof firmware_values / sizeof *firmware_values ? firmware_values[index].name : NULL;
        return system >= PROCESSOR && index < sizeof processor_values / sizeof *processor_values ? processor_values[index]
                                                                                               : NULL;
    }
    if (system == PROCESSORS) return index < processor_count() ? (write_number(digits, index), digits) : NULL;
    if (system == COMPUTER && index == 1) return L"CentralProcessor";
    if (index) return NULL;
    return system == HARDWARE ? L"DESCRIPTION" : system == DESCRIPTION ? L"System" : system == COMPUTER ? L"BIOS" : NULL;
}

static unsigned firmware_value(const Unit *name, Unit *out) {
    static uint8_t *table; // kept until the process ends
    static unsigned table_size;
    uint8_t *data = __atomic_load_n(&table, __ATOMIC_ACQUIRE);
    if (!data) {
        unsigned size = GetSystemFirmwareTable(0x52534d42, 0, NULL, 0);
        if (size <= SMBIOS_HEAD || !(data = HeapAlloc(GetProcessHeap(), 8, size))) return 0;
        if (GetSystemFirmwareTable(0x52534d42, 0, data, size) != size) {
            HeapFree(GetProcessHeap(), 0, data);
            return 0;
        }
        __atomic_store_n(&table_size, size, __ATOMIC_RELAXED); // the same in every thread
        uint8_t *expected = NULL;
        if (!__atomic_compare_exchange_n(&table, &expected, data, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) {
            HeapFree(GetProcessHeap(), 0, data);
            data = expected;
        }
    }
    for (unsigned i = 0; i < sizeof firmware_values / sizeof *firmware_values; ++i) {
        SmbiosRecord r;
        if (equal(name, firmware_values[i].name))
            return smbios_record(data, __atomic_load_n(&table_size, __ATOMIC_RELAXED), firmware_values[i].type, 0, &r)
                       ? smbios_text(r, firmware_values[i].at, out, HARDWARE_TEXT) : 0;
    }
    return 0;
}

static void processor_id(unsigned leaf, unsigned out[4]) {
    __asm__ volatile("cpuid" : "=a"(out[0]), "=b"(out[1]), "=c"(out[2]), "=d"(out[3]) : "a"(leaf), "c"(0));
}
static unsigned processor_mhz(unsigned index) {
    unsigned rows[64][6], count = processor_count(); // PROCESSOR_POWER_INFORMATION
    if (count > 64 || index >= count || WxePowerQuery(11, NULL, 0, rows, sizeof rows)) return 0;
    return rows[index][1];
}
static unsigned add_text(Unit *out, unsigned n, const Unit *more) {
    while (*more && n < HARDWARE_TEXT - 1) out[n++] = *more++;
    out[n] = 0;
    return n;
}

// The units of a text without its zero, or a number with *kind 4. Zero units
// stand for a value that is not there.
static unsigned hardware_value(int system, const Unit *name, unsigned *kind, Unit *out) {
    unsigned id[4], brand[12], n = 0;
    *kind = 1;
    if (system == COMPUTER) return equal(name, L"Identifier") ? add_text(out, 0, L"AT/AT COMPATIBLE") : 0;
    if (system == FIRMWARE) return firmware_value(name, out);
    if (system < PROCESSOR) return 0;
    if (equal(name, L"~MHz")) {
        unsigned mhz = processor_mhz((unsigned)system - PROCESSOR);
        *kind = 4;
        copy(out, &mhz, 4);
        return mhz != 0;
    }
    if (equal(name, L"ProcessorNameString")) {
        processor_id(0x80000000u, id);
        if (id[0] < 0x80000004u) return 0;
        for (unsigned i = 0; i < 3; ++i) processor_id(0x80000002u + i, brand + 4 * i);
        for (; n < 48 && ((uint8_t *)brand)[n]; ++n) out[n] = ((uint8_t *)brand)[n];
        out[n] = 0;
        return n;
    }
    processor_id(0, id);
    if (equal(name, L"VendorIdentifier")) {
        const unsigned vendor[3] = {id[1], id[3], id[2]};
        for (; n < 12; ++n) out[n] = ((const uint8_t *)vendor)[n];
        out[n] = 0;
        return n;
    }
    if (!equal(name, L"Identifier")) return 0;
    n = add_text(out, 0, id[1] == 0x756e6547 ? L"Intel64" : L"AMD64"); // "Genu"
    processor_id(1, id);
    unsigned family = id[0] >> 8 & 15, model = id[0] >> 4 & 15;
    if (family == 6 || family == 15) model |= id[0] >> 12 & 0xf0;
    if (family == 15) family += id[0] >> 20 & 255;
    n = add_text(out, n, L" Family ");
    n += write_number(out + n, family);
    n = add_text(out, n, L" Model ");
    n += write_number(out + n, model);
    n = add_text(out, n, L" Stepping ");
    return n + write_number(out + n, id[0] & 15);
}
