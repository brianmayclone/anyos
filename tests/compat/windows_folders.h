// SPDX-License-Identifier: MIT
#pragma once
__declspec(dllimport) unsigned __stdcall SHGetKnownFolderPath(const void *, unsigned, uintptr_t, uint16_t **);

static int known_folder_test(void) {
    static const uint32_t programs[] = {0x905e63b6, 0x494ec1bf, 0xb7659cb2, 0x1ad2d332};
    static const uint32_t unknown[4] = {0};
    static const uint32_t profiles[] = {0x0762d272, 0x4bb0c50a, 0x7d6982a3, 0x809b72cd};
    const uint16_t *expected = sizeof(uintptr_t) == 4 ? L"C:\\Program Files (x86)" : L"C:\\Program Files";
    uint16_t *one = 0, *two = 0;
    if (SHGetKnownFolderPath(programs, 0, 0, &one) || !one ||
        SHGetKnownFolderPath(programs, 0x4000, UINTPTR_MAX, &two) || !two || one == two)
        return 0;
    for (unsigned j = 0;; j++) {
        if (one[j] != expected[j] || two[j] != expected[j])
            return 0;
        if (!expected[j])
            break;
    }
    CoTaskMemFree(one);
    CoTaskMemFree(two);
    if (SHGetKnownFolderPath(profiles, 0, 0, &one) || !one)
        return 0;
    for (unsigned j = 0; j < sizeof L"C:\\Users" / 2; j++)
        if (one[j] != L"C:\\Users"[j])
            return 0;
    CoTaskMemFree(one);
    static const uint32_t common[][4] = {
        {0xa4115719, 0x491dd62e, 0x4be77caa, 0x67b0e38b}, // CommonStartMenu
        {0x0139d44e, 0x49f26afe, 0xaf3d9086, 0xb8ffe6ca}, // CommonPrograms
        {0xc4aa340d, 0x4863f20f, 0x7ef8efaf, 0x25bae6f2}, // PublicDesktop
        {0xed4824af, 0x45a8dce4, 0x79fce281, 0x34360865}, // PublicDocuments
    };
    for (unsigned j = 0; j < sizeof common / sizeof *common; ++j) {
        if (SHGetKnownFolderPath(common[j], 0x1000, 0, &one) || !one || !*one)
            return 0;
        CoTaskMemFree(one);
    }
    return SHGetKnownFolderPath(unknown, 0, 0, &one) == 0x80070002 && !one &&
           SHGetKnownFolderPath(programs, 0, 123, &two) == 0x80070057 && !two;
}
