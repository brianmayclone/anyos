// SPDX-License-Identifier: MIT
// Put the package from windows_msi_payload.wxs at C:\Session.msi.
// Checks the temporary _Property table of a session database.
typedef unsigned U;
typedef unsigned short W;
#define API __declspec(dllimport) U __stdcall
API MsiCloseHandle(U);
API MsiDatabaseOpenViewW(U, const W *, U *);
API MsiGetActiveDatabase(U);
API MsiOpenDatabaseW(const W *, const W *, U *);
API MsiOpenPackageW(const W *, U *);
API MsiRecordGetFieldCount(U);
API MsiRecordGetStringW(U, U, W *, U *);
API MsiCreateRecord(U);
API MsiRecordSetStringW(U, U, const W *);
API MsiSetPropertyW(U, const W *, const W *);
API MsiViewExecute(U, U);
API MsiViewFetch(U, U *);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);

static int same(const W *a, const W *b) {
    while (*a && *a == *b) ++a, ++b;
    return *a == *b;
}

static int text(U row, U field, const W *expected) {
    W value[300];
    U n = 300;
    return !MsiRecordGetStringW(row, field, value, &n) && same(value, expected);
}

// Count rows with this name and compare the value of the last one.
static U rows(U view, const W *name, const W *expected, U *total) {
    U row, count = 0, status;
    *total = 0;
    while (!(status = MsiViewFetch(view, &row))) {
        ++*total;
        if (MsiRecordGetFieldCount(row) != 2) return 100;
        if (text(row, 1, name)) {
            ++count;
            if (!text(row, 2, expected)) return 101;
        }
        // Empty properties must not have a row.
        if (text(row, 2, L"")) return 102;
        if (MsiCloseHandle(row)) return 103;
    }
    return status == 259 ? count : 104;
}

static U run(void) {
    const W *file = L"C:\\Session.msi", *all = L"SELECT * FROM _Property";
    U session, db, view, row, total, before;
    if (MsiOpenDatabaseW(file, 0, &db)) return 10;
    // A database without a session has no live properties.
    if (MsiDatabaseOpenViewW(db, all, &view) != 1615 || view) return 11;
    if (MsiCloseHandle(db) || MsiOpenPackageW(file, &session)) return 12;
    if (!(db = MsiGetActiveDatabase(session))) return 13;
    if (MsiDatabaseOpenViewW(db, all, &view)) return 14;
    if (MsiViewFetch(view, &row) != 1627 || MsiViewExecute(view, 0)) return 15;
    if (rows(view, L"ProductName", L"anyOS MSI Demo", &before) != 1 || before < 5) return 16;
    if (MsiSetPropertyW(session, L"INSTALLDIR", L"C:\\Program Files (x86)\\A \"B\"\\") ||
        MsiSetPropertyW(session, L"ProductName", L"Changed"))
        return 17;
    // An execution keeps its snapshot, the next one is current.
    if (MsiViewExecute(view, 0) ||
        rows(view, L"INSTALLDIR", L"C:\\Program Files (x86)\\A \"B\"\\", &total) != 1 ||
        total != before + 1)
        return 18;
    if (MsiViewExecute(view, 0) || rows(view, L"ProductName", L"Changed", &total) != 1) return 19;
    if (MsiSetPropertyW(session, L"INSTALLDIR", 0) || MsiViewExecute(view, 0) ||
        rows(view, L"INSTALLDIR", L"", &total) != 0 || total != before)
        return 20;
    if (MsiViewExecute(view, 0) || rows(view, L"WindowsFolder", L"C:\\Windows\\", &total) != 1)
        return 21;
    if (MsiCloseHandle(view)) return 22;

    // Projection, a literal and a bound parameter.
    if (MsiDatabaseOpenViewW(db, L"SELECT `Value` FROM `_Property` WHERE `Property` = 'ProductName'", &view) ||
        MsiViewExecute(view, 0) || MsiViewFetch(view, &row) || MsiRecordGetFieldCount(row) != 1 ||
        !text(row, 1, L"Changed"))
        return 23;
    U none;
    if (MsiViewFetch(view, &none) != 259 || none || MsiCloseHandle(view)) return 24;
    U key = MsiCreateRecord(1);
    if (!key || MsiRecordSetStringW(key, 1, L"ProductName") ||
        MsiDatabaseOpenViewW(db, L"SELECT `Value`,`Property` FROM `_Property` WHERE `Property`=?", &view) ||
        MsiViewExecute(view, key))
        return 25;
    // The view and an older record outlive both other handles.
    if (MsiCloseHandle(db) || MsiCloseHandle(session)) return 26;
    U other;
    if (!text(row, 1, L"Changed") || MsiViewFetch(view, &other) || !text(other, 1, L"Changed") ||
        !text(other, 2, L"ProductName"))
        return 27;
    if (MsiCloseHandle(row) || MsiCloseHandle(other) || MsiCloseHandle(key)) return 28;
    if (MsiCloseHandle(view)) return 29;
    // Opening the ordinary table and rejecting bad queries still work.
    if (MsiOpenPackageW(file, &session) || !(db = MsiGetActiveDatabase(session)) ||
        MsiDatabaseOpenViewW(db, L"SELECT * FROM `Property`", &view) || MsiViewExecute(view, 0) ||
        MsiViewFetch(view, &row) || MsiCloseHandle(row) || MsiCloseHandle(view))
        return 30;
    if (MsiDatabaseOpenViewW(db, L"SELECT `Missing` FROM `_Property`", &view) != 1615 || view)
        return 31;
    return MsiCloseHandle(db) || MsiCloseHandle(session) ? 32 : 0;
}

void mainCRTStartup(void) { ExitProcess(run()); }
