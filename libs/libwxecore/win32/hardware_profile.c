// SPDX-License-Identifier: MIT
// Questions about the computer that programs from the time of Windows XP
// still ask, for PE32 and PE32+: its hardware profile and NetBIOS.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif

static int fail(u32 error) {
    SetLastError(error);
    return 0;
}

// Windows has only this one profile since version 7, on every computer. It
// says nothing about the user or the device.
static const char profile[39] = "{846ee340-7039-11de-9d20-806e6f6e6963}";
typedef struct {
    u32 dock;
    char guid[39], name[80];
} ProfileA;
typedef struct {
    u32 dock;
    u16 guid[39], name[80];
} ProfileW;
_Static_assert(sizeof(ProfileA) == 124 && sizeof(ProfileW) == 244, "HW_PROFILE_INFO");
enum { UNDOCKED_OR_DOCKED = 3 }; // no docking station that could be asked

int WIN(GetCurrentHwProfileA, 4) API GetCurrentHwProfileA(ProfileA *out) {
    if (!out) return fail(87);
    __builtin_memset(out, 0, sizeof *out);
    out->dock = UNDOCKED_OR_DOCKED;
    __builtin_memcpy(out->guid, profile, sizeof profile);
    return 1;
}
int WIN(GetCurrentHwProfileW, 4) API GetCurrentHwProfileW(ProfileW *out) {
    if (!out) return fail(87);
    __builtin_memset(out, 0, sizeof *out);
    out->dock = UNDOCKED_OR_DOCKED;
    for (u32 i = 0; i < sizeof profile; ++i) out->guid[i] = (unsigned char)profile[i];
    return 1;
}

// There is no NetBIOS here, as on a Windows computer without its protocol:
// the list of adapters is empty and every other command finds no adapter.
typedef struct {
    unsigned char command, result, session, number;
    unsigned char *buffer;
    unsigned short length;
} Ncb; // the beginning of NCB
enum { NCB_ENUM = 0x37, NCB_ASYNC = 0x80, NRC_GOODRET = 0, NRC_BUFLEN = 1, NRC_BRIDGE = 0x23, NRC_INVADDRESS = 0x39 };

unsigned char WIN(Netbios, 4) API Netbios(Ncb *ncb) {
    if (!ncb) return NRC_INVADDRESS;
    unsigned char result = NRC_BRIDGE;
    if ((ncb->command & ~NCB_ASYNC) == NCB_ENUM) {
        result = ncb->buffer && ncb->length ? NRC_GOODRET : NRC_BUFLEN;
        if (result == NRC_GOODRET) ncb->buffer[0] = 0;
    }
    return ncb->result = result;
}
