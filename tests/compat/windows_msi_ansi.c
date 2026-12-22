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
MSI MsiViewExecute(U, U);
MSI MsiViewFetch(U, U *);
MSI MsiCloseHandle(U);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);

static int same(const char *a, const char *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return *a == *b;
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
    return 0;
}

void mainCRTStartup(void) { ExitProcess(run()); }
