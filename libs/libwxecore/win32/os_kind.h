// SPDX-License-Identifier: MIT
// SHLWAPI ordinal 437 reports the existing Win64 NT compatibility level.
// WXE has no Windows edition, Windows domain membership or terminal server.
EXPORT int IsOS(unsigned feature) {
    unsigned info[69] = {sizeof info};
    if (!GetVersionExW(info) || info[4] != 2)
        return 0;
    switch (feature) {
    case 1: return 1;            // OS_NT
    case 3: return info[1] >= 4; // OS_NT4ORGREATER
    case 7: return info[1] >= 5; // OS_WIN2000ORGREATER
    default: return 0;
    }
}
