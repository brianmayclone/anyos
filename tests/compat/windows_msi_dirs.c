// SPDX-License-Identifier: MIT
// Read-only PE32 costing probe. Supply the original Age of Empires III Trial
// MSI at C:\Session.msi. This never runs InstallExecuteSequence or writes files.
#define MSI __declspec(dllimport) unsigned __stdcall
MSI MsiOpenPackageA(const char *, unsigned *);
MSI MsiDoActionA(unsigned, const char *);
MSI MsiGetPropertyA(unsigned, const char *, char *, unsigned *);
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

static unsigned check(unsigned session) {
    unsigned result = cost(session);
    if (result) return 10 + result;
    if (!matches(session, "TARGETDIR", "C:\\")) return 15;
    if (!matches(session, "ABBASID_COMMON_MARKET",
                 "C:\\Age of Empires III\\art\\ui\\techs\\abbasid_common_market\\")) return 16;
    if (MsiSetPropertyA(session, "INSTALLDIR", "D:\\Games")) return 20;
    result = cost(session);
    if (result) return 20 + result;
    if (!matches(session, "ABBASID_COMMON_MARKET",
                 "D:\\Games\\art\\ui\\techs\\abbasid_common_market\\")) return 25;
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

void mainCRTStartup(void) {
    unsigned session = 0;
    if (MsiOpenPackageA("C:\\Session.msi", &session)) ExitProcess(1);
    unsigned result = check(session);
    if (MsiCloseHandle(session) && !result) result = 2;
    ExitProcess(result);
}
