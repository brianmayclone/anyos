// SPDX-License-Identifier: MIT
#include <stdint.h>
__declspec(dllimport) unsigned __stdcall MsiSetPropertyW(unsigned, const uint16_t *, const uint16_t *);
__declspec(dllimport) unsigned __stdcall MsiGetPropertyW(unsigned, const uint16_t *, uint16_t *, unsigned *);
__declspec(dllexport) unsigned __stdcall SetFlag(unsigned session) {
    uint16_t seed[4];
    unsigned n = 4;
    if (MsiGetPropertyW(session, L"Seed", seed, &n) || n != 1 || seed[0] != '3')
        return 1603;
    return MsiSetPropertyW(session, L"Flag", L"7");
}
__declspec(dllexport) unsigned __stdcall CancelAction(unsigned session) {
    (void)session;
    return 1602;
}
// Include a real relocation so several instances can coexist at different bases.
static const uint16_t *volatile required_property = L"PUBLIC_FLAG";
__declspec(dllexport) unsigned __stdcall RequireFlag(unsigned session) {
    uint16_t value[4];
    unsigned n = 4;
    if (MsiGetPropertyW(session, L"Flag", value, &n) || n != 1 || value[0] != '7')
        return 1603;
    n = 4;
    if (MsiGetPropertyW(session, required_property, value, &n) || n != 1 || value[0] != '1')
        return 1603;
    return 0;
}
