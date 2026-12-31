// SPDX-License-Identifier: MIT
// Shared PE32/PE32+ ABI for process-local dispatcher objects.
#pragma once
#include <stdint.h>
#include <stddef.h>

typedef uintptr_t DispatchHandle;
#ifdef _M_IX86
#include "runtime.h"
#define DISPATCH_CHILD ((DispatchHandle)0x51000000)
#define DISPATCH_TOKEN ((DispatchHandle)0x5a000000)
#define DISPATCH_PORT  ((DispatchHandle)0x53000000)
#define DISPATCH_TIMER ((DispatchHandle)0x54000000)
#define DISPATCH_QUEUE_TIMER ((DispatchHandle)0x55000000)
#define DISPATCH_JOB ((DispatchHandle)0x5c000000)
#define DISPATCH_IMPORT
#define dispatch_close CloseHandle
#define dispatch_wait WaitForSingleObject
#else
typedef uint32_t u32;
typedef uint16_t u16;
#define WIN(name, bytes) __declspec(dllexport)
#define DISPATCH_IMPORT __declspec(dllimport)
// Keep the low 24 bits for slot and generation on both architectures.
// Win64 kernel objects, file searches and CRT handles have their own tags.
#define DISPATCH_KEYED ((DispatchHandle)0x5d00000000)
#define DISPATCH_AFD ((DispatchHandle)0x5e00000000)
int close_keyed_event(DispatchHandle);
int close_afd(DispatchHandle);
#define DISPATCH_JOB ((DispatchHandle)0x5c00000000)
#define DISPATCH_CHILD ((DispatchHandle)0x5100000000)
#define DISPATCH_TOKEN ((DispatchHandle)0x5a00000000)
#define DISPATCH_PORT  ((DispatchHandle)0x5300000000)
#define DISPATCH_TIMER ((DispatchHandle)0x5400000000)
#define DISPATCH_QUEUE_TIMER ((DispatchHandle)0x5500000000)
#define dispatch_close WxeCloseHandle
#define dispatch_wait WxeWaitForSingleObject
DISPATCH_IMPORT void SetLastError(u32);
DISPATCH_IMPORT void Sleep(u32);
u32 GetTickCount(void);
#endif
#define DISPATCH_ID_MASK ((DispatchHandle)0xffffff)
DISPATCH_IMPORT u32 __stdcall dispatch_wait(DispatchHandle, u32);
DISPATCH_IMPORT int __stdcall dispatch_close(DispatchHandle);
int close_token(DispatchHandle);
int wxe_duplicate_token(uintptr_t source, uintptr_t handle, uintptr_t target, uintptr_t *out, uint32_t access,
                        int inherit, uint32_t flags);
int close_port(DispatchHandle);
int valid_job_port(DispatchHandle);
void poll_jobs(DispatchHandle);
int close_job(DispatchHandle);
int close_timer(DispatchHandle);
u32 wait_timer(DispatchHandle, u32);
int close_child(DispatchHandle);
u32 wait_child(DispatchHandle, u32);
