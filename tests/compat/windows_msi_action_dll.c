// SPDX-License-Identifier: MIT
#include <stdint.h>
__declspec(dllimport) unsigned __stdcall MsiSetPropertyW(unsigned, const uint16_t *, const uint16_t *);
__declspec(dllimport) unsigned __stdcall MsiGetPropertyW(unsigned, const uint16_t *, uint16_t *, unsigned *);
#ifdef WXE_TEST_UI_GUARD
__declspec(dllimport) unsigned __stdcall MsiSetExternalUIRecord(void *, unsigned, void *, void *);
#endif
#ifdef WXE_TEST_INPUTS
static int folder_input(unsigned session, const uint16_t *name, const uint16_t *expected) {
    uint16_t path[260];
    unsigned n = 260;
    if (MsiGetPropertyW(session, name, path, &n) || !n || n >= 260) return 0;
    for (unsigned i = 0; i <= n; ++i)
        if (path[i] != expected[i] || (!expected[i] && i != n)) return 0;
    return path[n] == 0;
}
#endif
#ifdef WXE_TEST_PAIR
// Continue discards return codes. Keep invalid transitions visible to Verify.
static int expect_flag(unsigned session, uint16_t expected) {
    uint16_t value[4];
    unsigned n = 4;
    if (!MsiGetPropertyW(session, L"Flag", value, &n) &&
        (expected ? n == 1 && value[0] == expected : n == 0)) return 1;
    MsiSetPropertyW(session, L"Flag", L"X");
    return 0;
}
__declspec(dllexport) unsigned __stdcall AdvanceFlag(unsigned session) {
    if (!expect_flag(session, '7') || MsiSetPropertyW(session, L"Flag", L"8"))
        return 1603;
    return 1602;
}
#endif
__declspec(dllexport) unsigned __stdcall SetFlag(unsigned session) {
#ifdef WXE_TEST_PAIR
    if (!expect_flag(session, 0) || MsiSetPropertyW(session, L"Flag", L"X")) return 1603;
#endif
#ifdef WXE_TEST_UI_GUARD
    if (MsiSetExternalUIRecord(0, 0, 0, 0) != 120)
        return 1603;
#endif
    uint16_t seed[4];
    unsigned n = 4;
    if (MsiGetPropertyW(session, L"Seed", seed, &n) || n != 1 || seed[0] != '3')
        return 1603;
#ifdef WXE_PRIVATE_STOP
    n = 4;
    if (MsiGetPropertyW(session, L"STOP_MODE", seed, &n)) return 1603;
    if (n && (n != 1 || (seed[0] != 'E' && seed[0] != 'S'))) return 1603;
    if (n && MsiSetPropertyW(session, L"PrivateStop", seed[0] == 'E' ? L"" : L"yes"))
        return 1603;
#endif
#ifdef WXE_TEST_COSTED
    uint16_t complete[4];
    n = 4;
    if (MsiGetPropertyW(session, L"CostingComplete", complete, &n) || n != 1 || complete[0] != '1')
        return 1603;
    n = 4;
    if (MsiGetPropertyW(session, L"ADDLOCAL", complete, &n)) return 1603;
    unsigned expected = n ? '2' : '1';
    n = 4;
    if (MsiGetPropertyW(session, L"PrimaryVolumeSpaceRequired", complete, &n) ||
        n != 1 || complete[0] != expected) return 1603;
#endif
#ifdef WXE_TEST_SCOPE
    n = 4;
    if (MsiGetPropertyW(session, L"CHANGE_SCOPE", complete, &n)) return 1603;
    if (n && MsiSetPropertyW(session, L"ALLUSERS", L"2")) return 1603;
#endif
#ifdef WXE_TEST_REMOVE_TIE
    n = 4;
    if (MsiGetPropertyW(session, L"CHANGE_REMOVE", complete, &n)) return 1603;
    if (n && MsiSetPropertyW(session, L"REMOVE", L"ALL")) return 1603;
#endif
#ifdef WXE_TEST_INPUTS
    if (!folder_input(session, L"SystemFolder.11111111_1111_1111_1111_111111111111", L"C:\\Windows\\SysWOW64\\") ||
        !folder_input(session, L"System64Folder.22222222_2222_2222_2222_222222222222", L"C:\\Windows\\System32\\"))
        return 1603;
#endif
#ifdef WXE_TEST_CANCEL_AFTER_SET
    // The client must see the property even when Continue hides cancellation.
    if (MsiSetPropertyW(session, L"Flag", L"7")) return 1603;
    return 1602;
#else
    return MsiSetPropertyW(session, L"Flag", L"7");
#endif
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
#ifdef WXE_TEST_PAIR
    if (!expect_flag(session, '8')) return 1603;
#else
    if (MsiGetPropertyW(session, L"Flag", value, &n) || n != 1 || value[0] != '7')
        return 1603;
    n = 4;
#endif
    if (MsiGetPropertyW(session, required_property, value, &n) || n != 1 || value[0] != '1')
        return 1603;
    return 0;
}
#ifdef WXE_DEFERRED
__declspec(dllimport) int MsiGetMode(unsigned, int);
__declspec(dllimport) unsigned MsiGetActiveDatabase(unsigned);
__declspec(dllimport) unsigned GetFileAttributesW(const uint16_t *);
__declspec(dllimport) uintptr_t CreateFileW(const uint16_t *, unsigned, unsigned, void *, unsigned, unsigned, uintptr_t);
__declspec(dllimport) int CloseHandle(uintptr_t);
static unsigned marker(const uint16_t *path) {
    uintptr_t h = CreateFileW(path, 0x40000000u, 0, 0, 1, 0, 0);
    return h != UINTPTR_MAX && CloseHandle(h) ? 0 : 1603;
}
#ifdef WXE_DEFERRED_FEATURE
__declspec(dllexport) unsigned MarkExtra(unsigned session) {
    (void)session;
    return marker(L"C:\\probe.extra");
}
__declspec(dllexport) unsigned MarkNoExtra(unsigned session) {
    (void)session;
    return marker(L"C:\\probe.noextra");
}
#endif
#ifdef WXE_DEFERRED_REMOVE_MARKER
__declspec(dllexport) unsigned MarkRemove(unsigned session) {
    (void)session;
    return marker(L"C:\\probe.remove");
}
#endif
__declspec(dllexport) unsigned CheckScript(unsigned session) {
    uint16_t value[40];
    unsigned n = 40;
    int mode = MsiGetMode(session, 17) ? 17 : MsiGetMode(session, 18) ? 18 : 16;
    const uint16_t *expected = L"C:\\Program Files (x86)\\MsiFeatures\\hello.txt";
#ifdef WXE_DEFERRED_MARKERS
    // The file batch can already be rolled back when UndoProbe runs.
    if (mode == 17) expected = L"C:\\probe.execute";
#endif
    if (!MsiGetMode(session, mode) || MsiGetActiveDatabase(session) ||
        MsiGetPropertyW(session, L"CustomActionData", value, &n) || n != 1 || value[0] != '0'+mode-16 ||
        !MsiSetPropertyW(session, L"Seed", L"5") ||
        GetFileAttributesW(expected) == UINT32_MAX)
        return 1603;
    n = 40;
    if (MsiGetPropertyW(session, L"Seed", value, &n) || n) return 1603;
    n = 40;
    if (MsiGetPropertyW(session, L"ProductCode", value, &n) || n != (mode == 18 ? 0u : 38u)) return 1603;
#ifdef WXE_DEFERRED_MARKERS
    if (mode == 16) return marker(L"C:\\probe.execute");
#else
    if (mode == 16) return 0;
#endif
    return marker(mode == 17 ? L"C:\\probe.undo" : L"C:\\probe.commit");
}
#endif
