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
IMPORT unsigned MsiDatabaseGetPrimaryKeysW(unsigned, const Unit *, unsigned *);
IMPORT unsigned MsiGetPropertyA(unsigned, const char *, char *, unsigned *);
IMPORT unsigned MsiOpenPackageW(const Unit *, unsigned *);
IMPORT unsigned MsiSetPropertyW(unsigned, const Unit *, const Unit *);
typedef int (*MessageHandler)(void *, unsigned, const Unit *);
IMPORT MessageHandler MsiSetExternalUIW(MessageHandler, unsigned, void *);
IMPORT int MsiProcessMessage(unsigned, unsigned, unsigned);
IMPORT unsigned MsiFormatRecordW(unsigned, unsigned, Unit *, unsigned *);
IMPORT unsigned MsiGetComponentStateW(unsigned, const Unit *, int *, int *);
IMPORT unsigned MsiRecordReadStream(unsigned, unsigned, unsigned char *, unsigned *);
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
        if (kind == 4) {
            size = 256;
            if (MsiRecordGetStringW(row, 2, value, &size) || !size || !same(name, value))
                ExitProcess(72);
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
static void bound_query(unsigned db) {
    unsigned v, row, r = MsiCreateRecord(2), none;
    const Unit *query = L"SELECT `Value` FROM `Property` WHERE `Property`=?";
    if (!r || MsiDatabaseOpenViewW(db, query, &v) || !MsiViewExecute(v, 0) ||
        MsiRecordSetStringW(r, 1, L"ProductCode") || MsiViewExecute(v, r) ||
        MsiRecordSetStringW(r, 1, L"MissingProperty") || MsiViewFetch(v, &row) ||
        MsiViewFetch(v, &none) != 259 || MsiViewExecute(v, r) ||
        MsiViewFetch(v, &none) != 259 || MsiCloseHandle(v))
        ExitProcess(80);
    Unit text[64];
    unsigned n = 64;
    if (MsiRecordGetStringW(row, 1, text, &n) || n != 38 || text[0] != '{' ||
        MsiCloseHandle(row))
        ExitProcess(81);
    query = L"SELECT `FeatureComponents`.`Component_` FROM `FeatureComponents`, `Component` "
            L"WHERE `Component`.`Component`=`FeatureComponents`.`Component_` "
            L"AND `Component`.`Component`=?";
    if (MsiDatabaseOpenViewW(db, query, &v) || MsiViewExecute(v, r) ||
        MsiViewFetch(v, &none) != 259 || MsiCloseHandle(v) || MsiCloseHandle(r))
        ExitProcess(82);
}
static void key_names(unsigned db) {
    unsigned record = 0;
    if (MsiDatabaseGetPrimaryKeysW(db, L"MissingTable", &record) != 1628 || record ||
        MsiDatabaseGetPrimaryKeysW(db, L"FeatureComponents", &record) ||
        MsiRecordGetFieldCount(record) != 2)
        ExitProcess(50);
    const Unit *expected[] = {L"FeatureComponents", L"Feature_", L"Component_"};
    for (unsigned i = 0; i < 3; ++i) {
        Unit name[32];
        unsigned count = 32;
        if (MsiRecordGetStringW(record, i, name, &count) || !same(name, expected[i]))
            ExitProcess(51 + i);
    }
    if (MsiCloseHandle(record))
        ExitProcess(54);
}
static unsigned notifications;
static int show(void *ctx, unsigned type, const Unit *message) {
    if (ctx != &notifications || type != 0x04000000 || !same(message, L"status 7, -13"))
        ExitProcess(60);
    if (MsiSetExternalUIW(0, 0, 0) != show)
        ExitProcess(61);
    ++notifications;
    return 2;
}
static void messages(unsigned package) {
    unsigned record = MsiCreateRecord(2);
    if (!record || MsiRecordSetStringW(record, 0, L"status [1], [2]{ [Missing]}") ||
        MsiRecordSetStringW(record, 1, L"[Flag]") || MsiRecordSetInteger(record, 2, -13))
        ExitProcess(62);
    Unit text[64];
    unsigned n = 0;
    if (MsiFormatRecordW(package, record, text, &n) != 234 || n != 13)
        ExitProcess(63);
    ++n;
    if (MsiFormatRecordW(package, record, text, &n) || !same(text, L"status 7, -13"))
        ExitProcess(64);
    if (MsiSetExternalUIW(show, 1u << 4, &notifications) ||
        MsiProcessMessage(package, 0x03000000, record) || notifications ||
        MsiProcessMessage(package, 0x04000000, record) != 2 || notifications != 1 ||
        MsiProcessMessage(package, 0x04000000, record) || MsiCloseHandle(record) ||
        MsiFormatRecordW(package, record, text, &n) != 6)
        ExitProcess(65);
}
static void component_state(unsigned package, unsigned db) {
    unsigned v, row, n = 256;
    Unit name[256];
    int installed, action;
    if (MsiGetComponentStateW(package, L"MissingComponent", &installed, &action) != 1607 ||
        installed != -1 || action != -1 ||
        MsiDatabaseOpenViewW(db, L"SELECT `Component` FROM `Component`", &v) ||
        MsiViewExecute(v, 0) || MsiViewFetch(v, &row) ||
        MsiRecordGetStringW(row, 1, name, &n) || !n ||
        MsiGetComponentStateW(package, name, &installed, &action) ||
        installed != 2 || action != -1 ||
        MsiGetComponentStateW(package, name, &installed, 0) != 87 ||
        MsiGetComponentStateW(db, name, &installed, &action) != 6 ||
        MsiCloseHandle(row) || MsiCloseHandle(v))
        ExitProcess(84);
}
static void ansi(unsigned db) {
    unsigned package, n = 0;
    char text[39];
    if (MsiOpenPackageW(PACKAGE, &package) ||
        MsiGetPropertyA(package, "ProductCode", text, &n) != 234 || n != 38)
        ExitProcess(55);
    ++n;
    if (MsiGetPropertyA(package, "ProductCode", text, &n) || n != 38 || text[0] != '{' ||
        text[37] != '}' || text[38] || MsiSetPropertyW(package, L"Flag", L"7") ||
        MsiGetPropertyA(package, "Flag", text, &n) || n != 1 || text[0] != '7' || text[1])
        ExitProcess(56);
    component_state(package, db);
    messages(package);
    if (MsiCloseHandle(package))
        ExitProcess(57);
}
// Set BINARY_STREAM_SIZE when the first row is a known PE payload.
#ifdef BINARY_STREAM_SIZE
static void streams(unsigned db) {
    unsigned v, row, n = 0;
    unsigned char data[509];
    if (MsiDatabaseOpenViewW(db, L"SELECT `Data`,`Name` FROM `Binary`", &v) ||
        MsiViewExecute(v, 0) || MsiViewFetch(v, &row) || MsiCloseHandle(v) ||
        MsiRecordIsNull(row, 1) || MsiRecordReadStream(row, 2, data, &n) != 87 ||
        MsiRecordReadStream(row, 1, 0, &n) || n != BINARY_STREAM_SIZE)
        ExitProcess(90);
    unsigned total = 0;
    do {
        n = sizeof(data);
        if (MsiRecordReadStream(row, 1, data, &n) || n > sizeof(data) ||
            (!total && (n < 2 || data[0] != 'M' || data[1] != 'Z')))
            ExitProcess(91);
        total += n;
        unsigned rest = 0;
        if (total > BINARY_STREAM_SIZE || MsiRecordReadStream(row, 1, 0, &rest) ||
            rest != BINARY_STREAM_SIZE - total)
            ExitProcess(92);
    } while (n);
    if (total != BINARY_STREAM_SIZE || MsiRecordClearData(row) ||
        MsiRecordReadStream(row, 1, data, &n) != 87 || MsiCloseHandle(row) ||
        MsiRecordReadStream(row, 1, data, &n) != 6)
        ExitProcess(93);
}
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
    ansi(db);
#ifdef BINARY_STREAM_SIZE
    streams(db);
#endif
    bound_query(db);
#ifdef CHECK_SEQUENCE
    // The WiX fixture stores ValidateProductID (700) after CostFinalize (1000).
    if (MsiDatabaseOpenViewW(db, L"SELECT Sequence, Action FROM InstallExecuteSequence ORDER By Sequence", &v))
        ExitProcess(94);
    for (unsigned pass = 0; pass < 2; ++pass) {
        int previous = INT32_MIN;
        unsigned count = 0, row, status;
        if (MsiViewExecute(v, 0)) ExitProcess(95);
        while (!(status = MsiViewFetch(v, &row))) {
            int current = MsiRecordGetInteger(row, 1);
            if (current < previous || MsiRecordIsNull(row, 2) || MsiCloseHandle(row))
                ExitProcess(96);
            previous = current;
            ++count;
        }
        if (status != 259 || count < 2) ExitProcess(97);
    }
    // Texts sort by their number in the string table: any fixed order, but all rows.
    if (MsiCloseHandle(v) ||
        MsiDatabaseOpenViewW(db, L"SELECT Sequence, Action FROM InstallExecuteSequence ORDER BY Action", &v) ||
        MsiViewExecute(v, 0))
        ExitProcess(98);
    unsigned sorted = 0, entry;
    while (!MsiViewFetch(v, &entry)) {
        ++sorted;
        MsiCloseHandle(entry);
    }
    if (sorted < 2 || MsiCloseHandle(v) ||
        !MsiDatabaseOpenViewW(db, L"SELECT * FROM InstallExecuteSequence ORDER BY Nothing", &v) ||
        !MsiDatabaseOpenViewW(db, L"SELECT * FROM InstallExecuteSequence ORDER BY Sequence DESC", &v))
        ExitProcess(98);
#endif
    key_names(db);
    check(db, L"SELECT * FROM `Property`", PROPERTIES, 1);
    check(db, L"SELECT * FROM `Property` WHERE `Property` = 'ProductCode'", 1, 1);
    check(db, L"SELECT * FROM `Feature`", FEATURES, 2);
    check(db,
          L"SELECT `FeatureComponents`.`Feature_`, `FeatureComponents`.`Component_` FROM "
          L"`FeatureComponents`",
          LINKS, 3);
    check(db,
          L"SELECT `Feature`.`Feature`, `FeatureComponents`.`Feature_` FROM "
          L"`FeatureComponents`, `Feature` WHERE `Feature`.`Feature`=`FeatureComponents`.`Feature_`",
          LINKS, 4);
    check(db,
          L"SELECT `Feature_`, `Component_` FROM `FeatureComponents`, `Feature` "
          L"WHERE `Feature`=`Feature_` ORDER BY `Feature`, `Component_`",
          LINKS, 5);
    if (!MsiDatabaseOpenViewW(db, L"SELECT A.x FROM Feature, FeatureComponents "
                                   L"WHERE Feature.Feature=FeatureComponents.Feature_", &v) || v ||
        !MsiDatabaseOpenViewW(db, L"SELECT Feature.Title FROM Feature, FeatureComponents "
                                   L"WHERE Feature.Feature=Feature.Title", &v) || v)
        ExitProcess(73);
    if (MsiCloseHandle(db) || MsiCloseHandle(db) != 6)
        ExitProcess(5);
    ExitProcess(0);
}
