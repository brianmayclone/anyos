// SPDX-License-Identifier: MIT
// Check the COM diagnostic in isolation, including GUID byte order and the
// thread number used to match activation to a later exception in the guest.
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

typedef struct { uint8_t bytes[16]; } Guid;
static uint32_t thread;
static uint32_t GetCurrentThreadId(void) { return thread; }
static char output[160];
static void OutputDebugStringA(const char *text) {
    assert(strlen(text) < sizeof output);
    strcpy(output, text);
}
#include "com_log.h"

int main(void) {
    const Guid cls = {{3,2,1,0,5,4,7,6,8,9,10,11,12,13,14,15}};
    const Guid iid = {{0xff,0xee,0xdd,0xcc,0xbb,0xaa,0x99,0x88,0x77,0x66,0x55,0x44,0x33,0x22,0x11,0}};
    thread = UINT32_MAX;
    com_missing(&cls, &iid, UINT32_MAX);
    assert(!strcmp(output, "wxe com: class {00010203-0405-0607-0809-0a0b0c0d0e0f} is not registered, context ffffffff"
                           " interface {ccddeeff-aabb-8899-7766-554433221100} T4294967295\n"));
    thread = 7;
    com_missing(&cls, &iid, 1);
    assert(strstr(output, "context 00000001 interface ") && strstr(output, "} T7\n"));
    com_log("interface", &iid, "failed:", 0x80004002);
    assert(!strcmp(output, "wxe com: interface {ccddeeff-aabb-8899-7766-554433221100} failed: 80004002\n"));
    puts("COM diagnostics OK");
}
