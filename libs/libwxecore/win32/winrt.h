// SPDX-License-Identifier: MIT
// Shared WinRT and AppModel allocation in the calling PE's process.
#pragma once
#ifdef _M_IX86
#include "runtime.h"
void *malloc(size_t);
void free(void *);
void *__stdcall CoTaskMemAlloc(u32);
#else
#include <stddef.h>
#include <stdint.h>
typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
#define WIN(name, bytes) __declspec(dllexport)
__declspec(dllimport) uintptr_t GetProcessHeap(void);
__declspec(dllimport) void *HeapAlloc(uintptr_t, u32, size_t);
__declspec(dllimport) int HeapFree(uintptr_t, u32, void *);
static void *malloc(size_t n) { return HeapAlloc(GetProcessHeap(), 0, n); }
static void free(void *p) { HeapFree(GetProcessHeap(), 0, p); }
// Win64 CoTaskMemFree uses the same process heap.
#define CoTaskMemAlloc malloc
#endif
