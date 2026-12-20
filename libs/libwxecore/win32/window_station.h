// SPDX-License-Identifier: MIT
// WXE binds a process to its launch desktop. The loader populates the PEB
// only for a matching session owner. This local USER handle supports queries
// only and never grants compositor, clipboard or input privileges.
static const char process_station[] = "WinSta0";

uintptr_t WIN(GetProcessWindowStation, 0) GetProcessWindowStation(void) {
    u32 session;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &session)) return 0;
    if (!session) {
        SetLastError(6);
        return 0;
    }
    return (uintptr_t)process_station;
}

static int station_query(uintptr_t object, int index, void *out, u32 bytes, u32 *needed, u32 width) {
    if (!object || object != GetProcessWindowStation()) {
        SetLastError(6);
        return 0;
    }
    static const char type[] = "WindowStation";
    static const u32 flags[] = {0, 0, 1}; // Not inheritable, WSF_VISIBLE
    const char *name = NULL;
    u32 size;
    switch (index) {
    case 1: size = sizeof flags; break;
    case 2: name = process_station; size = width * sizeof process_station; break;
    case 3: name = type; size = width * sizeof type; break;
    default:
        SetLastError(87);
        return 0;
    }
    if (needed) *needed = size;
    if (!out || bytes < size) {
        SetLastError(122);
        return 0;
    }
    for (u32 i = 0; i < size; ++i) {
        uint8_t value = name ? (i % width ? 0 : name[i / width]) : ((const uint8_t *)flags)[i];
        ((uint8_t *)out)[i] = value;
    }
    return 1;
}

int WIN(GetUserObjectInformationW, 20) GetUserObjectInformationW(
    uintptr_t object, int index, void *out, u32 bytes, u32 *needed) {
    return station_query(object, index, out, bytes, needed, 2);
}

int WIN(GetUserObjectInformationA, 20) GetUserObjectInformationA(
    uintptr_t object, int index, void *out, u32 bytes, u32 *needed) {
    return station_query(object, index, out, bytes, needed, 1);
}
