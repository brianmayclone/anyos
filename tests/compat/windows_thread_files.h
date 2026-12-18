// SPDX-License-Identifier: MIT
// Thread creation must not take a snapshot of Windows file handles. Open
// two different files after CreateThread, each from a different thread.
#pragma once
#ifndef _M_IX86
IMPORT unsigned ResumeThread(uintptr_t);
#endif

struct thread_files {
    uintptr_t parent, worker;
    uint16_t path[260];
};

static unsigned __stdcall file_worker(void *arg) {
    struct thread_files *files = arg;
    files->worker = CreateFileW(files->path, 0x40000000, 0, 0, 3, 0, 0);
    if (files->worker == UINTPTR_MAX || files->worker == files->parent)
        return 1;
    unsigned n;
    if (!WriteFile(files->parent, "A", 1, &n, 0) || n != 1 || !CloseHandle(files->parent))
        return 2;
    // Leave the worker's file open for the parent at position 1.
    return !WriteFile(files->worker, "B", 1, &n, 0) || n != 1 ? 3 : 0;
}

static int check_thread_file(const uint16_t *path, unsigned length, char first) {
    uintptr_t file = CreateFileW(path, 0x80000000, 0, 0, 3, 0, 0);
    if (file == UINTPTR_MAX)
        return 0;
    char buf[3];
    unsigned n;
    int ok = ReadFile(file, buf, sizeof buf, &n, 0) && n == length &&
             buf[0] == first && (length == 1 || buf[1] == 'C');
    return CloseHandle(file) && ok && DeleteFileW(path);
}

static int test_thread_files(void) {
    struct thread_files files;
    uint16_t dir[260], path[260];
    if (!GetTempPathW(260, dir) || !GetTempFileNameW(dir, L"PAR", 0, path) ||
        !GetTempFileNameW(dir, L"WRK", 0, files.path))
        return 1;
    unsigned tid, code, n;
    uintptr_t thread = CreateThread(0, 0, file_worker, &files, 4, &tid);
    if (!thread)
        return 2;
    files.parent = CreateFileW(path, 0x40000000, 0, 0, 3, 0, 0);
    if (files.parent == UINTPTR_MAX || ResumeThread(thread) != 1 ||
        WaitForSingleObject(thread, 5000) || !GetExitCodeThread(thread, &code) || !CloseHandle(thread))
        return 3;
    if (code)
        return 3 + code;
    if (!WriteFile(files.worker, "C", 1, &n, 0) || n != 1 || !CloseHandle(files.worker) ||
        !check_thread_file(path, 1, 'A') || !check_thread_file(files.path, 2, 'B'))
        return 7;
    return 0;
}
