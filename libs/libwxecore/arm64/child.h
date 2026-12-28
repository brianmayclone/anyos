// SPDX-License-Identifier: MIT
// A separate duplicate of the kernel process handle owns the initial
// thread lifetime. Preserve the native handle's low bits for wait/close.
#define FIRST_TAG 0x5100000000ULL
#define FIRST(h) (((unsigned long long)(h) & ~0xffffULL) == FIRST_TAG)
#define OWNER(h) (0x52000000ULL | ((unsigned long long)(h) & 0xffff))
