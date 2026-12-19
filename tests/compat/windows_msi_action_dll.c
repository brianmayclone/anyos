// SPDX-License-Identifier: MIT
#include <stdint.h>
__declspec(dllimport) unsigned MsiSetPropertyW(unsigned, const uint16_t *, const uint16_t *);
__declspec(dllexport) unsigned SetFlag(unsigned session) {
    return MsiSetPropertyW(session, L"Flag", L"7");
}
__declspec(dllexport) unsigned CancelAction(unsigned session) {
    (void)session;
    return 1602;
}
