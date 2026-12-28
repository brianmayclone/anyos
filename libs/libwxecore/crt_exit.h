// SPDX-License-Identifier: MIT
// A module owns its table. The process table and executable TLS callback
// live in one CRT instance, shared by all API set names.
typedef struct {
    Init *begin, *end, *limit;
} ExitTable;
static ExitTable process_exit;
static Callback tls_exit;

#ifdef _M_IX86
static CS exit_guard = {.lock = -1};
static void *grow_table(void *p, size_t bytes) { return realloc(p, bytes); }
static void free_table(void *p) { free(p); }
#else
static uint64_t exit_guard[5] = {0, UINT32_MAX};
static void *grow_table(void *p, size_t bytes) {
    return p ? HeapReAlloc(GetProcessHeap(), 0, p, bytes)
             : HeapAlloc(GetProcessHeap(), 0, bytes);
}
static void free_table(void *p) {
    if (p)
        HeapFree(GetProcessHeap(), 0, p);
}
#endif

CRT int _initialize_onexit_table(ExitTable *table) {
    if (!table)
        return -1;
    table->begin = table->end = table->limit = NULL;
    return 0;
}

CRT int _register_onexit_function(ExitTable *table, Init function) {
    if (!table || !function)
        return -1;
    EnterCriticalSection(&exit_guard);
    if (table->end == table->limit) {
        size_t used = table->begin ? (size_t)(table->end - table->begin) : 0;
        size_t capacity = used ? used * 2 : 32;
        Init *items = NULL;
        if (capacity > used && capacity <= SIZE_MAX / sizeof(Init))
            items = grow_table(table->begin, capacity * sizeof(Init));
        if (!items) {
            LeaveCriticalSection(&exit_guard);
            return -1;
        }
        table->begin = items;
        table->end = items + used;
        table->limit = items + capacity;
    }
    *table->end++ = function;
    LeaveCriticalSection(&exit_guard);
    return 0;
}

CRT int _execute_onexit_table(ExitTable *table) {
    if (!table)
        return -1;
    // Pop before calling out. A callback can register another function or
    // cause a reallocation, so never keep an interior pointer across it.
    for (;;) {
        EnterCriticalSection(&exit_guard);
        if (table->begin == table->end) {
            Init *items = table->begin;
            _initialize_onexit_table(table);
            LeaveCriticalSection(&exit_guard);
            free_table(items);
            return 0;
        }
        Init next = *--table->end;
        LeaveCriticalSection(&exit_guard);
        next();
    }
}

CRT int _crt_atexit(Init fn) { return _register_onexit_function(&process_exit, fn); }
// quick_exit runs only the functions registered for it.
static ExitTable quick_exits;
CRT int _crt_at_quick_exit(Init fn) { return _register_onexit_function(&quick_exits, fn); }
CRT int atexit(Init fn) { return _crt_atexit(fn); }
CRT void _register_thread_local_exe_atexit_callback(Callback cb) {
    EnterCriticalSection(&exit_guard);
    tls_exit = cb;
    LeaveCriticalSection(&exit_guard);
}
CRT void _cexit(void) {
    EnterCriticalSection(&exit_guard);
    Callback cb = tls_exit;
    tls_exit = NULL;
    LeaveCriticalSection(&exit_guard);
    if (cb)
        cb(NULL, 0, NULL);
    _execute_onexit_table(&process_exit);
}
CRT __declspec(noreturn) void exit(int code) {
    _cexit();
    ExitProcess(code);
}
CRT __declspec(noreturn) void _exit(int code) { ExitProcess(code); }
CRT __declspec(noreturn) void quick_exit(int code) {
    _execute_onexit_table(&quick_exits);
    ExitProcess(code);
}
