// SPDX-License-Identifier: MIT
#pragma once
#include <stdint.h>

typedef struct {
    unsigned size, mask;
    uintptr_t owner;
    const void *verb, *file, *args, *dir;
    int show;
    uintptr_t instance, list, class_name, class_key;
    unsigned hotkey;
    uintptr_t icon, process;
} TestShellInfo;
__declspec(dllimport) int __stdcall ShellExecuteExW(TestShellInfo *);
__declspec(dllimport) int __stdcall ShellExecuteExA(TestShellInfo *);
