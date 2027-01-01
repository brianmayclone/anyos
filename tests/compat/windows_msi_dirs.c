// SPDX-License-Identifier: MIT
// Read-only PE32 costing probe. Supply the original Age of Empires III Trial
// MSI at C:\Session.msi. This never runs InstallExecuteSequence or writes files.
#define MSI __declspec(dllimport) unsigned __stdcall
MSI MsiOpenPackageA(const char *, unsigned *);
MSI MsiDoActionA(unsigned, const char *);
MSI MsiGetPropertyA(unsigned, const char *, char *, unsigned *);
MSI MsiGetTargetPathA(unsigned, const char *, char *, unsigned *);
MSI MsiGetTargetPathW(unsigned, const unsigned short *, unsigned short *, unsigned *);
MSI MsiSetTargetPathA(unsigned, const char *, const char *);
MSI MsiSetTargetPathW(unsigned, const unsigned short *, const unsigned short *);
MSI MsiSetPropertyA(unsigned, const char *, const char *);
MSI MsiCloseHandle(unsigned);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);

static int matches(unsigned session, const char *name, const char *expected) {
    char value[260];
    unsigned size = sizeof(value);
    if (MsiGetPropertyA(session, name, value, &size) || size >= sizeof(value))
        return 0;
    for (unsigned i = 0; i < size; ++i)
        if (!expected[i] || value[i] != expected[i])
            return 0;
    return !value[size] && !expected[size];
}

#ifdef WXE_DIRECTORY_KEYS
static unsigned check(unsigned session) {
    if (MsiDoActionA(session, "CostInitialize") || MsiDoActionA(session, "FileCost")) return 10;
    if (MsiDoActionA(session, "CostFinalize")) return 11;
    if (!matches(session, "Locale@Variant", "C:\\lang@variant\\") ||
        !matches(session, "Child@Key", "C:\\lang@variant\\messages\\")) return 12;
    if (MsiSetTargetPathA(session, "Locale@Variant", "D:\\New")) return 13;
    if (!matches(session, "Child@Key", "D:\\New\\messages\\")) return 14;
    if (!MsiSetTargetPathA(session, "Locale@Variant", "D:\\..\\Outside")) return 15;
    if (!matches(session, "Child@Key", "D:\\New\\messages\\")) return 16;
    return 0;
}
#else
static unsigned target(unsigned session, const char *expected) {
    static const char name[] = "ABBASID_COMMON_MARKET";
    static const unsigned short wide_name[] = L"ABBASID_COMMON_MARKET";
    char a[260];
    unsigned short w[260];
    unsigned len = 0;
    while (expected[len]) ++len;
    // Both calls must report the required length excluding the terminator.
    unsigned n = 2;
    a[2] = '!';
    if (MsiGetTargetPathA(session, name, a, &n) != 234 || n != len || a[2] != '!') return 1;
    n = 2;
    w[2] = 0x5555;
    if (MsiGetTargetPathW(session, wide_name, w, &n) != 234 || n != len || w[2] != 0x5555)
        return 2;
    n = len + 1;
    a[len] = '!';
    if (MsiGetTargetPathA(session, name, a, &n) || n != len || a[len]) return 3;
    n = len + 1;
    w[len] = 0x5555;
    if (MsiGetTargetPathW(session, wide_name, w, &n) || n != len || w[len]) return 4;
    for (unsigned i = 0; i < len; ++i)
        if (a[i] != expected[i] || w[i] != (unsigned char)expected[i]) return 5;
    n = 260;
    if (MsiGetTargetPathA(session, "NO_SUCH_DIRECTORY", a, &n) != 267) return 6;
    n = 260;
    if (MsiGetTargetPathW(session, L"NO_SUCH_DIRECTORY", w, &n) != 267) return 7;
    n = 260;
    if (MsiGetTargetPathA(0, name, a, &n) != 6) return 8;
    n = 260;
    if (MsiGetTargetPathW(0, wide_name, w, &n) != 6) return 9;
    return 0;
}

static unsigned cost(unsigned session) {
    if (MsiDoActionA(session, "CostInitialize")) return 1;
    if (MsiDoActionA(session, "FileCost")) return 2;
    if (MsiDoActionA(session, "CostFinalize")) return 3;
    if (!matches(session, "CostingComplete", "1")) return 4;
    // Independent File, Feature, FeatureComponents and Component exports give
    // 305 files in 31 active components totalling 653080923 bytes.
    if (!matches(session, "PrimaryVolumeSpaceRequired", "1275549")) return 7;
    return 0;
}

static unsigned retarget(unsigned session) {
    // No explicit recost between the setters and the reads. Check both the
    // resolved Directory table and the property used by package UI actions.
    const char *first = "C:\\Test Folder\\art\\ui\\techs\\abbasid_common_market\\";
    if (MsiSetTargetPathA(session, "INSTALLDIR", "C:\\Test Folder")) return 70;
    if (!matches(session, "INSTALLDIR", "C:\\Test Folder\\") ||
        !matches(session, "ABBASID_COMMON_MARKET", first)) return 71;
    if (target(session, first)) return 72;
    const char *second = "C:\\Second\\art\\ui\\techs\\abbasid_common_market\\";
    if (MsiSetTargetPathW(session, L"INSTALLDIR", L"C:\\Second\\")) return 73;
    if (!matches(session, "ABBASID_COMMON_MARKET", second)) return 74;
    if (target(session, second)) return 75;
    if (MsiSetTargetPathA(0, "INSTALLDIR", "C:\\Third") != 6 ||
        MsiSetTargetPathW(0, L"INSTALLDIR", L"C:\\Third") != 6) return 76;
    if (MsiSetTargetPathA(session, "NO_SUCH_DIRECTORY", "C:\\Third") != 267 ||
        MsiSetTargetPathW(session, L"NO_SUCH_DIRECTORY", L"C:\\Third") != 267) return 77;
    if (MsiSetTargetPathA(session, 0, "C:\\Third") != 87 ||
        MsiSetTargetPathW(session, L"INSTALLDIR", 0) != 87) return 78;
    if (MsiSetTargetPathA(session, "INSTALLDIR", "relative") != 267 ||
        MsiSetTargetPathW(session, L"INSTALLDIR", L"C:\\..\\Third") != 267) return 79;
    // A failed setter must leave the prior directory tree usable.
    if (!matches(session, "TARGETDIR", "C:\\") ||
        !matches(session, "ABBASID_COMMON_MARKET", second) || target(session, second)) return 80;
    if (!matches(session, "INSTALLDIR", "C:\\Second\\")) return 81;
    if (MsiDoActionA(session, "CostFinalize") || target(session, second) ||
        !matches(session, "CostingComplete", "1")) return 82;
    return 0;
}

static unsigned check(unsigned session) {
    unsigned result = cost(session);
    if (result) return 10 + result;
    if (!matches(session, "TARGETDIR", "C:\\")) return 15;
    const char *initial = "C:\\Age of Empires III\\art\\ui\\techs\\abbasid_common_market\\";
    if (!matches(session, "ABBASID_COMMON_MARKET", initial)) return 16;
    result = target(session, initial);
    if (result) return 50 + result;
    result = retarget(session);
    if (result) return result;
    if (MsiSetPropertyA(session, "INSTALLDIR", "D:\\Games")) return 20;
    result = cost(session);
    if (result) return 20 + result;
    const char *relocated = "D:\\Games\\art\\ui\\techs\\abbasid_common_market\\";
    if (!matches(session, "ABBASID_COMMON_MARKET", relocated)) return 25;
    result = target(session, relocated);
    if (result) return 60 + result;
    if (MsiSetPropertyA(session, "INSTALLDIR", "D:\\..\\Outside")) return 30;
    // A failed recost must clear both public status properties, even if
    // the UI does not repeat CostInitialize or FileCost.
    if (MsiDoActionA(session, "CostFinalize") != 1620) return 35;
    if (!matches(session, "CostingComplete", "0")) return 36;
    if (!matches(session, "PrimaryVolumeSpaceRequired", "")) return 37;
    if (MsiSetPropertyA(session, "INSTALLDIR", "D:\\Games")) return 38;
    if (MsiDoActionA(session, "CostFinalize")) return 39;
    if (!matches(session, "CostingComplete", "1")) return 40;
    if (!matches(session, "PrimaryVolumeSpaceRequired", "1275549")) return 41;
    if (MsiSetPropertyA(session, "INSTALLDIR", "D:\\..\\Outside")) return 42;
    if (MsiDoActionA(session, "CostInitialize")) return 31;
    if (MsiDoActionA(session, "FileCost")) return 32;
    if (!MsiDoActionA(session, "CostFinalize")) return 33;
    if (!matches(session, "CostingComplete", "0")) return 34;
    return 0;
}

#endif

void mainCRTStartup(void) {
    unsigned session = 0;
    if (MsiOpenPackageA("C:\\Session.msi", &session)) ExitProcess(1);
    unsigned result = check(session);
    if (MsiCloseHandle(session) && !result) result = 2;
    ExitProcess(result);
}
