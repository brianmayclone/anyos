// The lraw command waits for a real pointer press in the client area.
API int RegisterRawInputDevices(const u32 *, u32, u32);
API u32 GetRegisteredRawInputDevices(u32 *, u32 *, u32);
API u32 GetRawInputData(u32, u32, u32 *, u32 *, u32);

static u32 raw_buttons;

static int raw_registration_test(u32 h, int interactive) {
    u32 devices[6] = {0x20001, 0, h, 0x60001, 0, 0}, copy[6], count = 0;
    if (RegisterRawInputDevices(devices, 1, 8) || GetLastError() != 87 ||
        !RegisterRawInputDevices(devices, 2, 12) || GetRegisteredRawInputDevices(0, &count, 12) || count != 2)
        return 0;
    count = 1;
    if (GetRegisteredRawInputDevices(copy, &count, 12) != (u32)-1 || count != 2 || GetLastError() != 122 ||
        GetRegisteredRawInputDevices(copy, &count, 12) != 2 || copy[2] != h || copy[3] != 0x60001)
        return 0;
    devices[1] = 1;
    if (RegisterRawInputDevices(devices, 1, 12) || GetLastError() != 87)
        return 0;
    devices[2] = 0;
    devices[4] = 0x100;
    if (RegisterRawInputDevices(devices, 2, 12) || GetLastError() != 87 ||
        GetRegisteredRawInputDevices(copy, &count, 12) != 2)
        return 0;
    devices[4] = 1;
    if (!RegisterRawInputDevices(devices, 2, 12) || GetRegisteredRawInputDevices(0, &count, 12) || count)
        return 0;
    devices[1] = 0;
    return !interactive || RegisterRawInputDevices(devices, 1, 12);
}

static int raw_message_test(u32 h, u32 token) {
    u32 data[10], n = 0;
    if (GetRawInputData(token, 0x10000003, 0, &n, 16) || n != 40 ||
        GetRawInputData(token, 0x10000005, data, &n, 16) != 16 || data[0] || data[1] != 40 || data[3] ||
        GetRawInputData(token, 0x10000003, data, &n, 16) != (u32)-1 || n != 40 || GetLastError() != 122 ||
        GetRawInputData(token, 0x10000003, data, &n, 16) != 40)
        return 0;
    raw_buttons |= data[5];
    DefWindowProcW(h, 0xff, 0, token);
    return GetRawInputData(token, 0x10000003, data, &n, 16) == (u32)-1 && GetLastError() == 6;
}
