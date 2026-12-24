// SPDX-License-Identifier: MIT
// The classic event log. Every source writes to the Application log, a file
// in the .evt format: a header, EVENTLOGRECORDs and an end record. A full
// log starts anew and keeps counting its records.
#include "dispatcher.h"
#ifdef _M_IX86
void *malloc(size_t);
void free(void *);
#define log_alloc malloc
#define log_free free
#else
typedef uint8_t u8;
DISPATCH_IMPORT uintptr_t GetProcessHeap(void);
DISPATCH_IMPORT void *HeapAlloc(uintptr_t, u32, size_t);
DISPATCH_IMPORT int HeapFree(uintptr_t, u32, void *);
#define log_alloc(n) HeapAlloc(GetProcessHeap(), 0, n)
#define log_free(p) ((p) ? (void)HeapFree(GetProcessHeap(), 0, p) : (void)0)
#endif
DISPATCH_IMPORT uintptr_t __stdcall CreateFileW(const u16 *, u32, u32, void *, u32, u32, uintptr_t);
DISPATCH_IMPORT int __stdcall CreateDirectoryW(const u16 *, void *);
DISPATCH_IMPORT int __stdcall ReadFile(uintptr_t, void *, u32, u32 *, void *);
DISPATCH_IMPORT int __stdcall WriteFile(uintptr_t, const void *, u32, u32 *, void *);
DISPATCH_IMPORT u32 __stdcall GetFileSize(uintptr_t, u32 *);
DISPATCH_IMPORT u32 __stdcall SetFilePointer(uintptr_t, int, int *, u32);
DISPATCH_IMPORT int __stdcall SetEndOfFile(uintptr_t);
DISPATCH_IMPORT int __stdcall CloseHandle(uintptr_t);
DISPATCH_IMPORT u32 __stdcall GetLastError(void);
DISPATCH_IMPORT void __stdcall Sleep(u32);
DISPATCH_IMPORT int __stdcall GetComputerNameW(u16 *, u32 *);
DISPATCH_IMPORT void __stdcall GetSystemTimeAsFileTime(uint64_t *);
DISPATCH_IMPORT int __stdcall MultiByteToWideChar(u32, u32, const char *, int, u16 *, int);

enum {
    SIGNATURE = 0x654c664c, // "LfLe"
    MAX_LOG = 1 << 20,
    MAX_RECORD = 256 << 10,
    INVALID_PARAMETER = 87, INVALID_HANDLE = 6, NO_MEMORY = 8, NOT_SUPPORTED = 50, SHARING = 32,
    INSUFFICIENT_BUFFER = 122, END_OF_FILE = 38, CORRUPT = 1500,
};
typedef struct {
    u32 bytes, signature, major, minor, start, end, next, oldest, max, flags, retention, bytes_again;
} Header;
typedef struct {
    u32 bytes, marks[4], begin, end, next, oldest, bytes_again;
} Tail;
typedef struct {
    u32 length, signature, number, generated, written, id;
    u16 type, strings, category, flags;
    u32 closing, string_offset, sid_length, sid_offset, data_length, data_offset;
} Record;
_Static_assert(sizeof(Header) == 48 && sizeof(Tail) == 40 && sizeof(Record) == 56, "event log file format");

static int fail(u32 code) {
    SetLastError(code);
    return 0;
}

// ---- The file --------------------------------------------------------

static const u16 directory[] = u"C:\\Windows\\System32\\config", file[] = u"C:\\Windows\\System32\\config\\AppEvent.Evt";

// One writer or several readers at a time, across all processes.
static uintptr_t open_log(int write) {
    if (write)
        CreateDirectoryW(directory, NULL);
    for (unsigned i = 0;; ++i) {
        uintptr_t h = CreateFileW(file, write ? 0xc0000000 : 0x80000000, write ? 0 : 1, NULL, write ? 4 : 3, 0x80, 0);
        if (h != (uintptr_t)-1 || GetLastError() != SHARING || i == 200)
            return h;
        Sleep(5);
    }
}
static int put(uintptr_t h, u32 at, const void *data, u32 bytes) {
    u32 done = 0;
    return SetFilePointer(h, (int)at, NULL, 0) == at && WriteFile(h, data, bytes, &done, NULL) && done == bytes;
}
static int get_header(uintptr_t h, Header *head) {
    u32 done = 0;
    SetFilePointer(h, 0, NULL, 0);
    return ReadFile(h, head, sizeof *head, &done, NULL) && done == sizeof *head && head->bytes == sizeof *head &&
           head->signature == SIGNATURE && head->start == sizeof *head && head->end >= sizeof *head &&
           head->end <= MAX_LOG + MAX_RECORD && head->next && head->oldest <= head->next;
}
static u32 append(Record *record) {
    uintptr_t h = open_log(1);
    if (h == (uintptr_t)-1)
        return GetLastError();
    Header head;
    if (!get_header(h, &head)) {
        Header fresh = {sizeof head, SIGNATURE, 1, 1, sizeof head, sizeof head, 1, 1, MAX_LOG, 0, 0, sizeof head};
        head = fresh;
    }
    if (head.end + record->length > MAX_LOG) {
        head.end = sizeof head;
        head.oldest = head.next;
    }
    record->number = head.next++;
    u32 at = head.end;
    head.end += record->length;
    Tail tail = {sizeof tail, {0x11111111, 0x22222222, 0x33333333, 0x44444444},
                 sizeof head, head.end, head.next, head.oldest, sizeof tail};
    int ok = put(h, at, record, record->length) && put(h, head.end, &tail, sizeof tail) && SetEndOfFile(h) &&
             put(h, 0, &head, sizeof head);
    u32 error = ok ? 0 : GetLastError();
    CloseHandle(h);
    return error;
}

// ---- Sources ---------------------------------------------------------

static struct {
    uintptr_t handle;
    u16 name[256];
} sources[32];
static uintptr_t next_source;
static u32 lock;
static void enter(void) {
    while (__atomic_exchange_n(&lock, 1, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void leave(void) { __atomic_store_n(&lock, 0, __ATOMIC_RELEASE); }

uintptr_t WIN(RegisterEventSourceW, 8) RegisterEventSourceW(const u16 *server, const u16 *name) {
    if (server && *server)
        return fail(NOT_SUPPORTED);
    unsigned n = 0;
    while (name && n < 256 && name[n])
        n++;
    if (!n || n == 256)
        return fail(INVALID_PARAMETER);
    enter();
    for (unsigned i = 0; i < 32; ++i) {
        if (sources[i].handle)
            continue;
        uintptr_t h = (++next_source << 8) | 0x80 | i;
        sources[i].handle = h;
        for (unsigned j = 0; j <= n; ++j)
            sources[i].name[j] = name[j];
        leave();
        return h;
    }
    leave();
    return fail(NO_MEMORY);
}

uintptr_t WIN(RegisterEventSourceA, 8) RegisterEventSourceA(const char *server, const char *name) {
    if (server && *server)
        return fail(NOT_SUPPORTED);
    u16 wide[256];
    unsigned n = 0;
    while (name && n < 3 * 255 && name[n])
        ++n;
    if (!n || name[n] || !MultiByteToWideChar(0, 0, name, n + 1, wide, 256))
        return fail(INVALID_PARAMETER);
    return RegisterEventSourceW(NULL, wide);
}

int WIN(DeregisterEventSource, 4) DeregisterEventSource(uintptr_t h) {
    unsigned i = h & 31;
    enter();
    int valid = h && sources[i].handle == h;
    if (valid) {
        sources[i].handle = 0;
        for (unsigned j = 0; j < 256; ++j)
            sources[i].name[j] = 0;
    }
    leave();
    return valid ? 1 : fail(INVALID_HANDLE);
}

// ---- Writing ---------------------------------------------------------

typedef struct {
    u8 *data; // NULL while the size is measured
    u32 used;
} Space;
static u32 add(Space *s, const void *data, u32 bytes) {
    u32 at = s->used;
    if (s->data)
        __builtin_memcpy(s->data + at, data, bytes);
    s->used += bytes;
    return at;
}
static void add_text(Space *s, const u16 *text) {
    static const u16 empty;
    u32 n = 0;
    if (!text)
        text = &empty;
    while (n < 32767 && text[n])
        ++n;
    add(s, text, n * 2);
    add(s, &empty, 2);
}
static void add_ansi(Space *s, const char *text) {
    int units = text ? MultiByteToWideChar(0, 0, text, -1, NULL, 0) : 0;
    if (units <= 0 || units > 32768) {
        add_text(s, NULL);
        return;
    }
    if (s->data)
        MultiByteToWideChar(0, 0, text, -1, (u16 *)(s->data + s->used), units);
    s->used += (u32)units * 2;
}
static void align(Space *s) {
    static const u32 zero;
    add(s, &zero, -s->used & 3);
}
static u32 unix_time(void) {
    uint64_t now, unit = 10000000ull << 32;
    GetSystemTimeAsFileTime(&now);
    now -= 116444736000000000ull;
    u32 seconds = 0;
    for (int i = 0; i < 33; ++i, unit >>= 1) { // No 64-bit division on i386.
        seconds <<= 1;
        if (now >= unit) {
            now -= unit;
            seconds |= 1;
        }
    }
    return seconds;
}

static int report(uintptr_t h, Record record, const u8 *sid, u32 size, const void *strings, int wide,
                  const void *data) {
    u16 name[256], computer[64];
    enter();
    int valid = h && sources[h & 31].handle == h;
    if (valid)
        __builtin_memcpy(name, sources[h & 31].name, sizeof name);
    leave();
    if (!valid)
        return fail(INVALID_HANDLE);
    if ((record.strings && !strings) || (size && !data))
        return fail(INVALID_PARAMETER);
    if (size > MAX_RECORD)
        return fail(INVALID_PARAMETER);
    u32 units = 64;
    if (!GetComputerNameW(computer, &units))
        computer[0] = 0;
    record.signature = SIGNATURE;
    record.generated = record.written = unix_time();
    record.sid_length = sid ? 8 + 4 * sid[1] : 0;
    record.data_length = size;
    Space s = {NULL, 0};
    for (;;) {
        add(&s, &record, sizeof record);
        add_text(&s, name);
        add_text(&s, computer);
        align(&s);
        record.sid_offset = add(&s, sid, record.sid_length);
        record.string_offset = s.used;
        for (u32 i = 0; i < record.strings; ++i) {
            if (wide)
                add_text(&s, ((const u16 *const *)strings)[i]);
            else
                add_ansi(&s, ((const char *const *)strings)[i]);
        }
        record.data_offset = add(&s, data, size);
        align(&s);
        record.length = s.used + 4;
        add(&s, &record.length, 4);
        if (s.data)
            break;
        if (s.used > MAX_RECORD)
            return fail(INVALID_PARAMETER);
        s.data = log_alloc(s.used);
        if (!s.data)
            return fail(NO_MEMORY);
        s.used = 0;
    }
    u32 error = append((Record *)s.data);
    log_free(s.data);
    return error ? fail(error) : 1;
}

int WIN(ReportEventW, 36) ReportEventW(uintptr_t h, u16 type, u16 category, u32 id, const void *sid, u16 count,
                                       u32 size, const u16 *const *strings, const void *data) {
    Record record = {.id = id, .type = type, .strings = count, .category = category};
    return report(h, record, sid, size, strings, 1, data);
}
int WIN(ReportEventA, 36) ReportEventA(uintptr_t h, u16 type, u16 category, u32 id, const void *sid, u16 count,
                                       u32 size, const char *const *strings, const void *data) {
    Record record = {.id = id, .type = type, .strings = count, .category = category};
    return report(h, record, sid, size, strings, 0, data);
}

// ---- Reading ---------------------------------------------------------

typedef struct {
    u32 magic, started, next; // Record for the next sequential read
} Reader;
enum { READER = 0x676f4c57 };

uintptr_t WIN(OpenEventLogW, 8) OpenEventLogW(const u16 *server, const u16 *source) {
    if (server && *server)
        return fail(NOT_SUPPORTED);
    if (!source || !*source)
        return fail(INVALID_PARAMETER);
    Reader *r = log_alloc(sizeof *r);
    if (!r)
        return fail(NO_MEMORY);
    r->magic = READER;
    r->started = r->next = 0;
    return (uintptr_t)r;
}
static Reader *reader(uintptr_t h) {
    Reader *r = (Reader *)h;
    if (h < 65536 || (h & 3) || r->magic != READER) {
        fail(INVALID_HANDLE);
        return NULL;
    }
    return r;
}
int WIN(CloseEventLog, 4) CloseEventLog(uintptr_t h) {
    Reader *r = reader(h);
    if (!r)
        return 0;
    r->magic = 0;
    log_free(r);
    return 1;
}
// A log nobody has written to is empty.
static int range(u32 *oldest, u32 *next) {
    Header head;
    *oldest = *next = 1;
    uintptr_t h = open_log(0);
    if (h == (uintptr_t)-1)
        return GetLastError() == 2 || GetLastError() == 3;
    if (get_header(h, &head)) {
        *oldest = head.oldest;
        *next = head.next;
    }
    CloseHandle(h);
    return 1;
}
int WIN(GetNumberOfEventLogRecords, 8) GetNumberOfEventLogRecords(uintptr_t h, u32 *count) {
    u32 oldest, next;
    if (!reader(h))
        return 0;
    if (!count)
        return fail(INVALID_PARAMETER);
    if (!range(&oldest, &next))
        return 0;
    *count = next - oldest;
    return 1;
}
int WIN(GetOldestEventLogRecord, 8) GetOldestEventLogRecord(uintptr_t h, u32 *number) {
    u32 oldest, next;
    if (!reader(h))
        return 0;
    if (!number)
        return fail(INVALID_PARAMETER);
    if (!range(&oldest, &next))
        return 0;
    *number = next == oldest ? 0 : oldest;
    return 1;
}

static const Record *find(const u8 *log, const Header *head, u32 number) {
    for (u32 at = head->start; at + sizeof(Record) <= head->end;) {
        const Record *r = (const Record *)(log + at);
        if (r->signature != SIGNATURE || r->length < sizeof *r || r->length > head->end - at)
            return NULL;
        if (r->number == number)
            return r;
        at += r->length;
    }
    return NULL;
}
int WIN(ReadEventLogW, 28) ReadEventLogW(uintptr_t h, u32 flags, u32 offset, void *out, u32 bytes, u32 *read,
                                         u32 *needed) {
    enum { SEQUENTIAL = 1, SEEK = 2, FORWARDS = 4, BACKWARDS = 8 };
    Reader *r = reader(h);
    if (!r)
        return 0;
    if (!out || !read || !needed || !(flags & SEQUENTIAL) == !(flags & SEEK) ||
        !(flags & FORWARDS) == !(flags & BACKWARDS))
        return fail(INVALID_PARAMETER);
    *read = *needed = 0;
    uintptr_t log = open_log(0);
    if (log == (uintptr_t)-1)
        return GetLastError() == 2 || GetLastError() == 3 ? fail(END_OF_FILE) : 0;
    Header head;
    u8 *data = NULL;
    u32 error = 0, done = 0;
    if (!get_header(log, &head))
        error = CORRUPT;
    else if (!(data = log_alloc(head.end)))
        error = NO_MEMORY;
    else if (SetFilePointer(log, 0, NULL, 0) || !ReadFile(log, data, head.end, &done, NULL) || done != head.end)
        error = CORRUPT;
    CloseHandle(log);
    u32 number = flags & SEEK ? offset : r->started ? r->next : flags & FORWARDS ? head.oldest : head.next - 1;
    if (!error && (flags & SEEK) && (number < head.oldest || number >= head.next))
        error = INVALID_PARAMETER;
    // Records that were dropped since the last read are skipped.
    if (!error && number < head.oldest && (flags & FORWARDS))
        number = head.oldest;
    while (!error) {
        if (number < head.oldest || number >= head.next) {
            error = *read ? 0 : END_OF_FILE;
            break;
        }
        const Record *record = find(data, &head, number);
        if (!record) {
            error = CORRUPT;
            break;
        }
        if (record->length > bytes - *read) {
            if (!*read) {
                *needed = record->length;
                error = INSUFFICIENT_BUFFER;
            }
            break;
        }
        __builtin_memcpy((u8 *)out + *read, record, record->length);
        *read += record->length;
        number += flags & FORWARDS ? 1 : -1;
        r->next = number;
        r->started = 1;
    }
    log_free(data);
    return error ? fail(error) : 1;
}
