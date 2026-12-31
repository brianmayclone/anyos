/* SPDX-License-Identifier: MIT
 * The calls of kernel/src/syscall/windows/graphics_worker.rs. */
#ifndef ANYOS_WORKER_H
#define ANYOS_WORKER_H
#include <stdint.h>

enum { REGISTER = 0, NEXT = 1, ANSWER = 2, JOIN = 3, REACHED = 4, SHARE = 5, UNSHARE = 6, WAIT = 7, WAKE = 8 };
typedef uint64_t (__stdcall *Door)(uint32_t op, uint64_t a, uint64_t b, uint64_t c);
extern Door door;

/* The address of the shared memory behind a number of posix.c, 0 for none. */
uint64_t shared_address(int fd);
#endif
