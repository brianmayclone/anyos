// SPDX-License-Identifier: MIT
// A thread outlives its creator, even when both were started by CreateThread.
typedef struct {
    uintptr_t gate, child;
} NestedWorker;

static unsigned __stdcall nested_child(void *arg) {
    return WaitForSingleObject(((NestedWorker *)arg)->gate, 5000) == 0 ? 42 : 1;
}

static unsigned __stdcall nested_creator(void *arg) {
    NestedWorker *w = arg;
    w->child = CreateThread(0, 0, nested_child, w, 0, 0);
    return w->child ? 0 : 1;
}

static int test_nested_worker(void) {
    NestedWorker w;
    w.gate = CreateEventExW(0, 0, 0, 0x1f0003);
    w.child = 0;
    uintptr_t creator = CreateThread(0, 0, nested_creator, &w, 0, 0);
    unsigned status;
    return w.gate && creator && !WaitForSingleObject(creator, 3000) && CloseHandle(creator) &&
           w.child && WaitForSingleObject(w.child, 0) == 258 && SetEvent(w.gate) &&
           !WaitForSingleObject(w.child, 3000) && GetExitCodeThread(w.child, &status) &&
           status == 42 && CloseHandle(w.child) && CloseHandle(w.gate);
}
