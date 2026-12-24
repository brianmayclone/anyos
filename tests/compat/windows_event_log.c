// SPDX-License-Identifier: MIT
// Events reach the Application log and can be read in both directions.
#define I __declspec(dllimport)
#define S __stdcall
typedef unsigned short W;
typedef __SIZE_TYPE__ P;
typedef unsigned u32;
I void S ExitProcess(u32);
I u32 S GetLastError(void);
I P S RegisterEventSourceW(const W *, const W *);
I int S DeregisterEventSource(P);
I int S ReportEventW(P, W, W, u32, const void *, W, u32, const W *const *, const void *);
I int S ReportEventA(P, W, W, u32, const void *, W, u32, const char *const *, const void *);
I P S OpenEventLogW(const W *, const W *);
I int S ReadEventLogW(P, u32, u32, void *, u32, u32 *, u32 *);
I int S CloseEventLog(P);
I int S GetNumberOfEventLogRecords(P, u32 *);
I int S GetOldestEventLogRecord(P, u32 *);
typedef struct {
    u32 length, signature, number, generated, written, id;
    W type, strings, category, flags;
    u32 closing, string_offset, sid_length, sid_offset, data_length, data_offset;
} Record;
static int same(const W *a, const W *b) {
    while (*a && *a == *b)
        ++a, ++b;
    return *a == *b;
}
static u32 test(void) {
    static u32 buffer[256];
    static const unsigned char sid[] = {1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0}, data[] = {1, 2, 3, 4, 5};
    const W *wide[] = {L"first", L"second \u03a9"};
    const char *ansi[] = {"narrow"};
    Record *r = (Record *)buffer;
    const unsigned char *bytes = (const unsigned char *)buffer;
    u32 before, after, oldest, read, needed;
    P log = OpenEventLogW(0, L"Application"), source = RegisterEventSourceW(0, L"WXE event test");
    if (!log || !source || !GetNumberOfEventLogRecords(log, &before))
        return 1;
    if (!ReportEventW(source, 1, 7, 0xc0001234, sid, 2, sizeof data, wide, data))
        return 2;
    if (!ReportEventA(source, 4, 0, 5, 0, 1, 0, ansi, 0))
        return 3;
    if (!GetNumberOfEventLogRecords(log, &after) || !GetOldestEventLogRecord(log, &oldest) || !oldest)
        return 4;
    if (after != before + 2)
        return 5;
    // Backwards: the last event first.
    if (ReadEventLogW(log, 9, 0, buffer, 60, &read, &needed) || GetLastError() != 122 || needed < 60 || read)
        return 6;
    u32 one = needed;
    if (!ReadEventLogW(log, 9, 0, buffer, one, &read, &needed) || read != one || r->length != one ||
        buffer[one / 4 - 1] != one || r->signature != 0x654c664c)
        return 7;
    if (r->id != 5 || r->type != 4 || r->strings != 1 || r->sid_length || r->data_length ||
        !same((const W *)(bytes + r->string_offset), L"narrow") || !same((const W *)(r + 1), L"WXE event test"))
        return 8;
    u32 last = r->number;
    if (last != oldest + after - 1)
        return 9;
    if (!ReadEventLogW(log, 6, last - 1, buffer, sizeof buffer, &read, &needed))
        return 10;
    if (r->number != last - 1 || r->id != 0xc0001234 || r->type != 1 || r->category != 7 || r->strings != 2 ||
        r->sid_length != sizeof sid || r->data_length != sizeof data || !r->generated || (r->length & 3))
        return 11;
    const W *text = (const W *)(bytes + r->string_offset);
    if (!same(text, wide[0]) || !same(text + 6, wide[1]) || bytes[r->sid_offset + 8] != 18 ||
        bytes[r->data_offset + 4] != 5)
        return 12;
    if (read != r->length + one || ((Record *)(bytes + r->length))->number != last)
        return 13;
    if (ReadEventLogW(log, 5, 0, buffer, sizeof buffer, &read, &needed) || GetLastError() != 38)
        return 14;
    if (ReadEventLogW(log, 6, last + 1, buffer, sizeof buffer, &read, &needed) || GetLastError() != 87 ||
        ReadEventLogW(log, 3, 0, buffer, sizeof buffer, &read, &needed) || GetLastError() != 87)
        return 15;
    // The first record read backwards ends the log.
    if (!ReadEventLogW(log, 10, oldest, buffer, sizeof buffer, &read, &needed) || r->number != oldest ||
        ReadEventLogW(log, 9, 0, buffer, sizeof buffer, &read, &needed) || GetLastError() != 38)
        return 16;
    return CloseEventLog(log) && DeregisterEventSource(source) ? 0 : 17;
}
void mainCRTStartup(void) { ExitProcess(test()); }
