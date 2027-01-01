// SPDX-License-Identifier: MIT
// The procedure of a program for a file dialog, see file_hook.c.
#pragma once
#include <stdint.h>
typedef uintptr_t(__stdcall *FileHookProc)(uintptr_t, uint32_t, uintptr_t, uintptr_t);
typedef struct {
    void *request;
    FileHookProc proc;
    uintptr_t dialog, window;
} FileHook;
void wxe_file_hook_start(FileHook *, void *request, uint32_t flags, FileHookProc, uintptr_t owner);
// 0 if the program wants another file.
int wxe_file_hook_accepts(const FileHook *);
void wxe_file_hook_end(const FileHook *);
