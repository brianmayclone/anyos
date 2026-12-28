// SPDX-License-Identifier: MIT
// Both probes test registrations. The optional lraw command also waits for
// native pointer input, validates the packet and checks its lifetime.
typedef struct {
    uint16_t page, usage;
    uint32_t flags;
    uintptr_t target;
} ProbeRawDevice;
#ifdef _WIN64
#define RAW_API IMPORT
IMPORT uintptr_t DefWindowProcW(uintptr_t, unsigned, uintptr_t, uintptr_t);
#else
#define RAW_API API
#endif
RAW_API int RegisterRawInputDevices(const ProbeRawDevice *, unsigned, unsigned);
RAW_API unsigned GetRegisteredRawInputDevices(ProbeRawDevice *, unsigned *, unsigned);
RAW_API unsigned GetRawInputData(uintptr_t, unsigned, void *, unsigned *, unsigned);
RAW_API unsigned GetRawInputDeviceInfoA(uintptr_t, unsigned, void *, unsigned *);
#undef RAW_API

static unsigned raw_buttons;
// The name of the mouse, which is device 1, as a text of bytes.
static int raw_name_test(void) {
    char name[96];
    unsigned need = 0, room = sizeof name;
    if (GetRawInputDeviceInfoA(1, 0x20000007, 0, &need) || need < 8 || need > sizeof name) return 0;
    unsigned small = 4;
    if (GetRawInputDeviceInfoA(1, 0x20000007, name, &small) != ~0u || small != need) return 0;
    return GetRawInputDeviceInfoA(1, 0x20000007, name, &room) == need && name[0] == '\\' && name[4] == 'H' &&
           name[5] == 'I' && !name[need - 1];
}
static int raw_registration_test(uintptr_t h, int interactive) {
    ProbeRawDevice devices[2] = {{1, 2, 0, h}, {1, 6, 0, 0}}, copy[3];
    unsigned count = 0, size = sizeof *devices;
    if (!raw_name_test()) return 0;
    if (RegisterRawInputDevices(devices, 1, 8) || GetLastError() != 87 ||
        !RegisterRawInputDevices(devices, 2, size) || GetRegisteredRawInputDevices(0, &count, size) || count != 2)
        return 0;
    count = 1;
    if (GetRegisteredRawInputDevices(copy, &count, size) != ~0u || count != 2 || GetLastError() != 122 ||
        GetRegisteredRawInputDevices(copy, &count, size) != 2 || copy[0].target != h ||
        copy[1].page != 1 || copy[1].usage != 6)
        return 0;
    // A keyboard subscription may be bundled with an absent multi-axis
    // controller. Register, retarget and remove the latter independently.
    ProbeRawDevice mixed[2] = {{1, 6, 0, 0}, {1, 8, 0, 0}};
    count = 3;
    if (!RegisterRawInputDevices(mixed, 2, size) ||
        GetRegisteredRawInputDevices(copy, &count, size) != 3 || copy[2].usage != 8)
        return 0;
    mixed[1].target = h;
    if (!RegisterRawInputDevices(mixed, 2, size) ||
        GetRegisteredRawInputDevices(copy, &count, size) != 3 || copy[2].target != h)
        return 0;
    mixed[1].target = 0;
    mixed[1].flags = 1;
    if (!RegisterRawInputDevices(&mixed[1], 1, size) ||
        GetRegisteredRawInputDevices(copy, &count, size) != 2 || copy[1].usage != 6)
        return 0;
    devices[0].flags = 1;
    if (RegisterRawInputDevices(devices, 1, size) || GetLastError() != 87)
        return 0;
    devices[0].target = 0;
    devices[1].flags = 0x100;
    if (RegisterRawInputDevices(devices, 2, size) || GetLastError() != 87 ||
        GetRegisteredRawInputDevices(copy, &count, size) != 2)
        return 0;
    // A hidden window may ask for the input of the whole program.
    ProbeRawDevice sink = {1, 6, 0x100, h};
    if (!RegisterRawInputDevices(&sink, 1, size) ||
        GetRegisteredRawInputDevices(copy, &count, size) != 2 || copy[1].flags != 0x100 || copy[1].target != h)
        return 0;
    // Notifications about devices belong to an ordinary registration.
    ProbeRawDevice notify = {1, 2, 0x2000, h};
    if (!RegisterRawInputDevices(&notify, 1, size) ||
        GetRegisteredRawInputDevices(copy, &count, size) != 2 || copy[0].flags != 0x2000 || copy[0].target != h)
        return 0;
    // The mouse that is present arrives once: WM_INPUT_DEVICE_CHANGE, GIDC_ARRIVAL.
    uintptr_t event[12];
    if (!PeekMessageW((void *)event, h, 0xfe, 0xfe, 1) || (unsigned)event[1] != 0xfe || event[2] != 1 || !event[3] ||
        PeekMessageW((void *)event, h, 0xfe, 0xfe, 1))
        return 0;
    devices[1].flags = 1;
    if (!RegisterRawInputDevices(devices, 2, size) || GetRegisteredRawInputDevices(0, &count, size) || count)
        return 0;
    devices[0].flags = 0;
    devices[0].target = h;
    return !interactive || RegisterRawInputDevices(devices, 1, size);
}

static int raw_message_test(uintptr_t h, uintptr_t token) {
    enum { HEADER = 8 + 2 * sizeof(uintptr_t), PACKET = HEADER + 24 };
    unsigned data[PACKET / 4], n = 0;
    if (GetRawInputData(token, 0x10000003, 0, &n, HEADER) || n != PACKET ||
        GetRawInputData(token, 0x10000005, data, &n, HEADER) != HEADER || data[0] ||
        data[1] != PACKET || data[2] != 1 || data[HEADER / 4 - 1] ||
        GetRawInputData(token, 0x10000003, data, &n, HEADER) != ~0u || n != PACKET || GetLastError() != 122 ||
        GetRawInputData(token, 0x10000003, data, &n, HEADER) != PACKET)
        return 0;
#ifdef _WIN64
    if (GetRawInputData(token | (1ull << 32), 0x10000003, data, &n, HEADER) != ~0u || GetLastError() != 6)
        return 0;
#endif
    raw_buttons |= data[HEADER / 4 + 1];
    DefWindowProcW(h, 0xff, 0, token);
    return GetRawInputData(token, 0x10000003, data, &n, HEADER) == ~0u && GetLastError() == 6;
}
