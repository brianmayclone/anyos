// SPDX-License-Identifier: MIT
// WHERE clauses of installer queries: numbers, order, empty fields and several
// conditions, on the InstallExecuteSequence table of C:\where.msi. Any package
// will do. Exit code 0, or the failed line.
#include <stdint.h>
typedef unsigned U;
typedef unsigned short W;
#define API(t) __declspec(dllimport) t __stdcall
API(U) MsiOpenDatabaseW(const W *, const W *, U *);
API(U) MsiDatabaseOpenViewW(U, const W *, U *);
API(U) MsiViewExecute(U, U);
API(U) MsiViewFetch(U, U *);
API(U) MsiCreateRecord(U);
API(U) MsiRecordSetStringW(U, U, const W *);
API(U) MsiRecordSetInteger(U, U, int);
API(int) MsiRecordGetInteger(U, U);
API(int) MsiRecordIsNull(U, U);
API(U) MsiCloseHandle(U);
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)
#define SELECT L"SELECT `Action`,`Condition`,`Sequence` FROM `InstallExecuteSequence` WHERE "
static const U REFUSED = ~0u;
static U db;
static int first, last;

// The number of rows, with the sequence numbers of the first and the last
static U count(const W *query, U params) {
    U view, row, n = 0, status;
    if (MsiDatabaseOpenViewW(db, query, &view)) return REFUSED;
    CHECK(!MsiViewExecute(view, params));
    while (!(status = MsiViewFetch(view, &row))) {
        last = MsiRecordGetInteger(row, 3);
        if (!n++) first = last;
        MsiCloseHandle(row);
    }
    CHECK(status == 259 && !MsiCloseHandle(view));
    return n;
}

void start(void) {
    CHECK(!MsiOpenDatabaseW(L"C:\\where.msi", 0, &db));
    const U all = count(L"SELECT `Action`,`Condition`,`Sequence` FROM `InstallExecuteSequence`", 0);
    CHECK(all > 3 && all != REFUSED);
    CHECK(count(SELECT L"`Action`='InstallFinalize'", 0) == 1);
    const int end = first;
    CHECK(end > 1000);
    CHECK(count(SELECT L"`Action`<>'InstallFinalize'", 0) == all - 1);
    CHECK(count(SELECT L"`Action`<>'NoSuchAction'", 0) == all);
    const U late = count(SELECT L"`Sequence`>=1000 ORDER BY `Sequence`", 0);
    CHECK(late && late < all && first >= 1000 && last >= end);
    const U early = count(SELECT L"`Sequence`<1000 ORDER BY `Sequence`", 0);
    CHECK(early && first <= last && last < 1000);
    // A row without a number is in neither half.
    CHECK(late + early + count(SELECT L"`Sequence` IS NULL", 0) == all);
    CHECK(count(SELECT L"`Condition` IS NULL", 0) + count(SELECT L"`Condition` is not null", 0) == all);
    CHECK(count(SELECT L"`Sequence` > 999 AND `Sequence` <= 1000", 0) == count(SELECT L"`Sequence`=1000", 0));
    CHECK(count(SELECT L"`Sequence`>-5 AND `Action`='InstallFinalize'", 0) == 1);
    U record = MsiCreateRecord(2);
    CHECK(!MsiRecordSetStringW(record, 1, L"InstallFinalize") && !MsiRecordSetInteger(record, 2, end));
    CHECK(count(SELECT L"`InstallExecuteSequence`.`Action`=? AND `Sequence`=?", record) == 1 && first == end);
    CHECK(!MsiRecordSetInteger(record, 2, end + 1));
    CHECK(count(SELECT L"`Action`=? AND `Sequence`=?", record) == 0);
    CHECK(count(SELECT L"`Action`<'x'", 0) == REFUSED && count(SELECT L"`Sequence`='x'", 0) == REFUSED);
    CHECK(count(SELECT L"`Sequence`=1 AND", 0) == REFUSED && count(SELECT L"`Sequence` IS", 0) == REFUSED);
    CHECK(count(SELECT L"`Nothing`=1", 0) == REFUSED);
    ExitProcess(0);
}
