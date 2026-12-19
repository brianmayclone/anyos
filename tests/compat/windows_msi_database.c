// SPDX-License-Identifier: MIT
// Put a normal WiX MSI with ProductCode and one or more features at C:\probe.msi.
#include <stdint.h>
typedef uint16_t Unit;
#define IMPORT __declspec(dllimport)
IMPORT unsigned MsiOpenDatabaseW(const Unit *, const Unit *, unsigned *);
IMPORT unsigned MsiCloseHandle(unsigned);
IMPORT unsigned MsiDatabaseOpenViewW(unsigned, const Unit *, unsigned *);
IMPORT unsigned MsiViewExecute(unsigned, unsigned);
IMPORT unsigned MsiViewFetch(unsigned, unsigned *);
IMPORT unsigned MsiCreateRecord(unsigned);
IMPORT unsigned MsiRecordGetFieldCount(unsigned);
IMPORT int MsiRecordGetInteger(unsigned, unsigned);
IMPORT int MsiRecordIsNull(unsigned, unsigned);
IMPORT unsigned MsiRecordSetInteger(unsigned, unsigned, int);
IMPORT unsigned MsiRecordSetStringA(unsigned, unsigned, const char *);
IMPORT unsigned MsiRecordSetStringW(unsigned, unsigned, const Unit *);
IMPORT unsigned MsiRecordClearData(unsigned);
IMPORT unsigned MsiRecordGetStringW(unsigned, unsigned, Unit *, unsigned *);
IMPORT unsigned MsiDatabaseIsTablePersistentW(unsigned, const Unit *);
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
static int same(const Unit *x, const Unit *y) {
    while (*x && *x == *y) {
        ++x;
        ++y;
    }
    return *x == *y;
}
static void records(void) {
    unsigned record = MsiCreateRecord(2);
    if (!record || MsiCreateRecord(65536) || MsiRecordGetFieldCount(record) != 2 ||
        !MsiRecordIsNull(record, 1) || MsiRecordGetInteger(record, 1) != INT32_MIN)
        ExitProcess(40);
    Unit text[32];
    unsigned n = 32;
    if (MsiRecordSetInteger(record, 3, 0) != 87 ||
        MsiRecordSetInteger(record, 1, -2147483647) ||
        MsiRecordGetStringW(record, 1, text, &n) || n != 11 || !same(text, L"-2147483647"))
        ExitProcess(41);
    if (MsiRecordSetStringA(record, 0, "0042") || MsiRecordGetInteger(record, 0) != 42 ||
        MsiRecordSetStringW(record, 1, L"-21") || MsiRecordGetInteger(record, 1) != -21 ||
        MsiRecordSetStringW(record, 2, L"2147483648") ||
        MsiRecordGetInteger(record, 2) != INT32_MIN || MsiRecordIsNull(record, 2))
        ExitProcess(42);
    if (MsiRecordSetStringW(record, 1, L"") || !MsiRecordIsNull(record, 1) ||
        MsiRecordSetInteger(record, 2, INT32_MIN) || !MsiRecordIsNull(record, 2) ||
        MsiRecordClearData(record) || !MsiRecordIsNull(record, 0) ||
        MsiRecordGetFieldCount(record) != 2 || MsiCloseHandle(record) ||
        MsiRecordSetInteger(record, 0, 7) != 6)
        ExitProcess(43);
}
static void check(unsigned db, const Unit *sql, unsigned expected, unsigned kind) {
    unsigned v, row, count = 0, status, found = 0;
    if (MsiDatabaseOpenViewW(db, sql, &v) || MsiViewExecute(v, 0))
        ExitProcess(kind * 10);
    while (!(status = MsiViewFetch(v, &row))) {
        Unit name[256], value[256];
        unsigned n = 0;
        if (MsiRecordGetStringW(row, 1, name, &n) != 234 || !n || n >= 256)
            ExitProcess(kind * 10 + 1);
        unsigned size = 256;
        if (MsiRecordGetStringW(row, 1, name, &size) || size != n || name[n])
            ExitProcess(kind * 10 + 2);
        if (kind == 1 && same(name, L"ProductCode")) {
            size = 256;
            if (MsiRecordGetStringW(row, 2, value, &size) || size != 38 || value[0] != '{' ||
                value[37] != '}')
                ExitProcess(13);
            if (MsiRecordSetInteger(row, 2, 0) || MsiRecordGetInteger(row, 2) != 0 ||
                MsiRecordIsNull(row, 2) || MsiRecordClearData(row) || !MsiRecordIsNull(row, 1))
                ExitProcess(18);
            found++;
        }
        if (kind == 2 || kind == 3) {
            size = 256;
            if (MsiRecordGetStringW(row, kind == 2 ? 6 : 2, value, &size) || !size)
                ExitProcess(kind * 10 + 4);
        }
        if (MsiCloseHandle(row) || MsiCloseHandle(row) != 6)
            ExitProcess(kind * 10 + 5);
        ++count;
    }
    if (!count || status != 259 || (expected && count != expected) || MsiCloseHandle(v))
        ExitProcess(kind * 10 + 6);
    if (kind == 1 && found != 1)
        ExitProcess(17);
}
#ifndef PACKAGE
#define PACKAGE L"C:\\probe.msi"
#endif
#ifndef PROPERTIES
#define PROPERTIES 0
#define FEATURES 0
#define LINKS 0
#endif
void mainCRTStartup(void) {
    records();
    unsigned db = 0, v = 0;
    if (!MsiOpenDatabaseW(L"C:\\no-such-msi-file.msi", 0, &db) || db)
        ExitProcess(1);
    if (MsiOpenDatabaseW(PACKAGE, 0, &db) || !db)
        ExitProcess(2);
    if (MsiDatabaseIsTablePersistentW(db, L"Property") != 1 ||
        MsiDatabaseIsTablePersistentW(db, L"NoSuchTable") != 2)
        ExitProcess(3);
    if (!MsiDatabaseOpenViewW(db, L"SELECT * FROM `Property` WHERE", &v) || v)
        ExitProcess(4);
    check(db, L"SELECT * FROM `Property`", PROPERTIES, 1);
    check(db, L"SELECT * FROM `Feature`", FEATURES, 2);
    check(db,
          L"SELECT `FeatureComponents`.`Feature_`, `FeatureComponents`.`Component_` FROM "
          L"`FeatureComponents`",
          LINKS, 3);
    if (MsiCloseHandle(db) || MsiCloseHandle(db) != 6)
        ExitProcess(5);
    ExitProcess(0);
}
