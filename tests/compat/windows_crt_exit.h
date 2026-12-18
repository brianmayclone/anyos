// SPDX-License-Identifier: MIT
// Each module has a separate three-pointer table, even on i386.
typedef void (__cdecl *AtExitFn)(void);
typedef struct {
    AtExitFn *begin, *end, *limit;
} TestExitTable;
__declspec(dllimport) int _initialize_onexit_table(TestExitTable *);
__declspec(dllimport) int _register_onexit_function(TestExitTable *, AtExitFn);
__declspec(dllimport) int _execute_onexit_table(TestExitTable *);
__declspec(dllimport) int _crt_atexit(AtExitFn);
__declspec(dllimport) int atexit(AtExitFn);
__declspec(dllimport) void _cexit(void);
__declspec(dllimport) void _register_thread_local_exe_atexit_callback(
    void (__stdcall *)(void *, unsigned, void *));

static TestExitTable exit_module;
static unsigned exit_order, exit_count;

static void at_one(void) { exit_order = exit_order * 10 + 1; }
static void at_two(void) { exit_order = exit_order * 10 + 2; }
static void at_many(void) { ++exit_count; }
static void at_recursive(void) {
    exit_order = exit_order * 10 + 3;
    if (_register_onexit_function(&exit_module, at_two))
        exit_order = 99;
}
static void __stdcall at_tls(void *image, unsigned reason, void *reserved) {
    exit_order = exit_order * 10 + (!image && !reason && !reserved ? 4 : 9);
}
static int test_exit_tables(void) {
    TestExitTable second;
    if (!_initialize_onexit_table(NULL) || !_execute_onexit_table(NULL) ||
        !_register_onexit_function(NULL, at_one) ||
        _initialize_onexit_table(&exit_module) || _initialize_onexit_table(&second) ||
        !_register_onexit_function(&second, NULL) ||
        _register_onexit_function(&exit_module, at_one) ||
        _register_onexit_function(&exit_module, at_recursive))
        return 0;
    for (unsigned i = 0; i < 1153; ++i)
        if (_register_onexit_function(&second, at_many))
            return 0;
    if (_execute_onexit_table(&exit_module) || exit_count || exit_order != 321 ||
        _execute_onexit_table(&exit_module) || exit_order != 321 ||
        _execute_onexit_table(&second) || exit_count != 1153 ||
        second.begin || second.end || second.limit)
        return 0;
    exit_order = 0;
    if (_crt_atexit(at_one) || atexit(at_two))
        return 0;
    _register_thread_local_exe_atexit_callback(at_tls);
    _cexit();
    _cexit();
    return exit_order == 421;
}
