// SPDX-License-Identifier: MIT
// Put a read-only package containing ProductCode at C:\Session.msi.
// All imports from MSI.DLL are by ordinal, including the ANSI functions.
#include <stddef.h>
typedef unsigned U;
#define MSI __declspec(dllimport) U __stdcall
MSI MsiOpenPackageA(const char *, U *);
MSI MsiOpenDatabaseA(const char *, const char *, U *);
MSI MsiSetPropertyA(U, const char *, const char *);
MSI MsiGetPropertyA(U, const char *, char *, U *);
MSI MsiDatabaseOpenViewA(U, const char *, U *);
MSI MsiRecordGetStringA(U, U, char *, U *);
MSI MsiRecordReadStream(U, U, char *, U *);
MSI MsiViewExecute(U, U);
MSI MsiViewFetch(U, U *);
MSI MsiCloseAllHandles(void);
MSI MsiCloseHandle(U);
MSI MsiCreateRecord(U);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
__declspec(dllimport) U __stdcall CreateThread(void *, U, U (__stdcall *)(void *), void *, U, U *);
__declspec(dllimport) U __stdcall WaitForSingleObject(U, U);
__declspec(dllimport) int __stdcall CloseHandle(U);

static int same(const char *a, const char *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return *a == *b;
}
static U worker_result = 30;
static U __stdcall close_records(void *unused) {
    (void)unused;
    U first = MsiCreateRecord(1), second = MsiCreateRecord(2);
    U result = 0;
    if (!first || !second || first == second) result = 31;
    else if (MsiCloseAllHandles() != 2 || MsiCloseAllHandles() != 0) result = 32;
    else if (MsiCloseHandle(first) != 6 || MsiCloseHandle(second) != 6) result = 33;
    __atomic_store_n(&worker_result, result, __ATOMIC_RELEASE);
    return result;
}

// Keep a session, database, view and fetched record alive across a bulk close
// on a second thread. Count public handles only, including the referenced row.
static U close_mixed(const char *file, const char *code) {
    U session = 0, db = 0, view = 0, row = 0;
    if (MsiCloseAllHandles() != 0) return 34;
    if (MsiOpenPackageA(file, &session) || !session ||
        MsiOpenDatabaseA(file, NULL, &db) || !db ||
        MsiDatabaseOpenViewA(db, "SELECT * FROM `Property`", &view) || !view ||
        MsiViewExecute(view, 0) || MsiViewFetch(view, &row) || !row)
        return 35;
    U thread = CreateThread(NULL, 0, close_records, NULL, 0, NULL);
    if (!thread) return 36;
    U wait = WaitForSingleObject(thread, 5000);
    if (!CloseHandle(thread) || wait) return 37;
    U result = __atomic_load_n(&worker_result, __ATOMIC_ACQUIRE);
    if (result) return result;
    char text[256];
    U n = sizeof text;
    if (MsiGetPropertyA(session, "ProductCode", text, &n) || !same(text, code)) return 38;
    n = sizeof text;
    if (MsiRecordGetStringA(row, 1, text, &n) || !n) return 39;
    if (MsiCloseAllHandles() != 4 || MsiCloseAllHandles() != 0) return 40;
    if (MsiCloseHandle(row) != 6 || MsiCloseHandle(view) != 6 ||
        MsiCloseHandle(db) != 6 || MsiCloseHandle(session) != 6) return 41;
    return 0;
}

static U run(void) {
    const char *file = "C:\\Session.msi";
    U session = 0, db = 0, view = 0, row = 0;
    if (MsiOpenPackageA(NULL, &session) != 87 ||
        MsiOpenDatabaseA(file, (const char *)1, &db) != 50 || db)
        return 10;
    if (MsiOpenPackageA(file, &session) || !session) return 11;
    char code[40], text[256];
    U n = sizeof code;
    if (MsiGetPropertyA(session, "ProductCode", code, &n) || n != 38) return 12;
    if (MsiSetPropertyA(session, "", "x") != 87 ||
        MsiSetPropertyA(session, "WXE_TEST", "value with spaces")) return 13;
    n = sizeof text;
    if (MsiGetPropertyA(session, "WXE_TEST", text, &n) || !same(text, "value with spaces"))
        return 14;
    if (MsiSetPropertyA(session, "WXE_TEST", NULL)) return 15;
    n = sizeof text;
    if (MsiGetPropertyA(session, "WXE_TEST", text, &n) || n || text[0]) return 16;
    if (MsiCloseHandle(session) || MsiSetPropertyA(session, "X", "Y") != 6) return 17;
    if (MsiOpenDatabaseA(file, NULL, &db) || !db) return 18;
    if (MsiDatabaseOpenViewA(db, "SELECT `Value` FROM `Property` WHERE `Property`= 'ProductCode' ", &view))
        return 42;
    for (U pass = 0; pass < 2; ++pass) {
        n = sizeof text;
        if (MsiViewExecute(view, 0) || MsiViewFetch(view, &row) ||
            MsiRecordGetStringA(row, 1, text, &n) || !same(text, code) ||
            MsiRecordReadStream(row, 1, text, &n) != 87 ||
            MsiCloseHandle(row) || MsiViewFetch(view, &row) != 259)
            return 43;
    }
    if (MsiCloseHandle(view) ||
        MsiDatabaseOpenViewA(db, "SELECT * FROM Property WHERE Property='MissingProperty'", &view) ||
        MsiViewExecute(view, 0) || MsiViewFetch(view, &row) != 259 || MsiCloseHandle(view))
        return 44;
    if (MsiDatabaseOpenViewA(db, "SELECT * FROM Property WHERE Property='ProductCode", &view) != 1615 || view ||
        MsiDatabaseOpenViewA(db, "SELECT * FROM Property WHERE Property='ProductCode' OR 1=1", &view) != 1615 || view)
        return 45;
    if (MsiDatabaseOpenViewA(db, "SELECT * FROM `Property` WHERE", &view) != 1615 || view)
        return 19;
    if (MsiDatabaseOpenViewA(db, "SELECT * FROM `Property`", &view) ||
        MsiViewExecute(view, 0)) return 20;
    U status, found = 0;
    while ((status = MsiViewFetch(view, &row)) == 0) {
        n = sizeof text;
        if (MsiRecordGetStringA(row, 1, text, &n)) return 21;
        if (same(text, "ProductCode")) {
            n = 0;
            if (MsiRecordGetStringA(row, 2, NULL, &n) || n != 38) return 22;
            text[n] = '!';
            if (MsiRecordGetStringA(row, 2, text, &n) != 234 || n != 38 || text[n] != '!')
                return 23;
            ++n;
            if (MsiRecordGetStringA(row, 2, text, &n) || n != 38 || !same(text, code))
                return 24;
            ++found;
        }
        if (MsiCloseHandle(row) || MsiRecordGetStringA(row, 1, text, &n) != 6)
            return 25;
    }
    if (status != 259 || found != 1) return 26;
    if (MsiCloseHandle(view) || MsiCloseHandle(db)) return 27;
    return close_mixed(file, code);
}

void mainCRTStartup(void) { ExitProcess(run()); }
