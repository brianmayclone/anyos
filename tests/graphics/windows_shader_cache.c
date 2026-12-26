// SPDX-License-Identifier: MIT
// The shader cache of lavapipe, scripts/wxe-mesa/disk_cache_windows.c, on its
// own. Built and linked with Mesa's helpers by build-shader-cache-test.sh.
// The exit code is the number of the failed check.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "util/disk_cache.h"
#define CHECK(x) do { ++check; if (!(x)) { printf("check %d failed, error %lu\n", check, GetLastError()); return check; } } while (0)

static void path_of(const cache_key key, char *out) {
    char account[128];
    if (!GetEnvironmentVariableA("USERNAME", account, sizeof account)) strcpy(account, "User");
    GetEnvironmentVariableA("LOCALAPPDATA", out, 200);
    strcat(out, "\\Mesa\\Shaders\\"), strcat(out, account);
    sprintf(out + strlen(out), "\\%x\\%x", key[0] >> 4, key[0] & 15);
    for (int i = 1; i < CACHE_KEY_SIZE; ++i) sprintf(out + strlen(out), "%02x", key[i]);
}
static int same(struct disk_cache *c, const cache_key key, const void *data, size_t size) {
    size_t n = 1;
    void *p = disk_cache_get(c, key, &n);
    int ok = data ? p && n == size && !memcmp(p, data, size) : !p && !n;
    free(p);
    return ok;
}
int main(void) {
    int check = 0;
    static unsigned char data[300000];
    char first[400], second[400];
    for (size_t i = 0; i < sizeof data; ++i) data[i] = (unsigned char)(i * 31 >> 3);
    struct disk_cache *c = disk_cache_create("test", "one", 0), *other = disk_cache_create("test", "two", 0);
    CHECK(c && other);
    cache_key a, b, foreign;
    disk_cache_compute_key(c, "a", 1, a);
    disk_cache_compute_key(c, "b", 1, b);
    disk_cache_compute_key(other, "a", 1, foreign);
    CHECK(memcmp(a, b, CACHE_KEY_SIZE) && memcmp(a, foreign, CACHE_KEY_SIZE)); // drivers never share entries
    disk_cache_remove(c, a), disk_cache_remove(c, b);
    CHECK(same(c, a, NULL, 0));
    disk_cache_put(c, a, data, sizeof data, NULL);
    disk_cache_put(c, b, data + 1, 1, NULL);
    disk_cache_wait_for_idle(c);
    CHECK(same(c, a, data, sizeof data));
    CHECK(same(c, b, data + 1, 1));
    disk_cache_put(c, a, data, 1000, NULL); // replaces the entry
    disk_cache_wait_for_idle(c);
    CHECK(same(c, a, data, 1000));

    // An entry under the name of another one is refused.
    path_of(a, first), path_of(b, second);
    CHECK(CopyFileA(first, second, FALSE));
    CHECK(same(c, b, NULL, 0));
    // So is one with a changed byte, at any place, and a shortened one.
    HANDLE f = CreateFileA(first, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    CHECK(f != INVALID_HANDLE_VALUE);
    DWORD size = GetFileSize(f, NULL), n;
    CloseHandle(f);
    CHECK(size > 1000);
    for (DWORD at = 0; at < size; at += 1 + size / 40) {
        unsigned char byte;
        for (int back = 0; back < 2; ++back) {
            f = CreateFileA(first, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            CHECK(f != INVALID_HANDLE_VALUE);
            SetFilePointer(f, at, NULL, FILE_BEGIN);
            CHECK(ReadFile(f, &byte, 1, &n, NULL) && n == 1);
            byte ^= 0x40;
            SetFilePointer(f, at, NULL, FILE_BEGIN);
            CHECK(WriteFile(f, &byte, 1, &n, NULL) && n == 1);
            CloseHandle(f);
            CHECK(back ? same(c, a, data, 1000) : same(c, a, NULL, 0));
        }
    }
    f = CreateFileA(first, GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    SetFilePointer(f, size - 1, NULL, FILE_BEGIN);
    CHECK(SetEndOfFile(f));
    CloseHandle(f);
    CHECK(same(c, a, NULL, 0));
    f = CreateFileA(first, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL);
    CloseHandle(f);
    CHECK(same(c, a, NULL, 0));

    // What was stored before the cache closes still reaches the disk.
    for (int i = 0; i < 200; ++i) {
        cache_key k;
        disk_cache_compute_key(c, &i, sizeof i, k);
        disk_cache_put(c, k, data + i, 20000, NULL);
    }
    disk_cache_destroy(c);
    c = disk_cache_create("test", "one", 0);
    int found = 0;
    for (int tries = 0; tries < 100 && found < 200; ++tries, Sleep(50))
        for (; found < 200; ++found) {
            cache_key k;
            disk_cache_compute_key(c, &found, sizeof found, k);
            if (!same(c, k, data + found, 20000)) break;
        }
    CHECK(found == 200);
    for (int i = 0; i < 200; ++i) {
        cache_key k;
        disk_cache_compute_key(c, &i, sizeof i, k);
        disk_cache_remove(c, k);
        CHECK(same(c, k, NULL, 0));
    }
    disk_cache_remove(c, a), disk_cache_remove(c, b);
    disk_cache_destroy(c), disk_cache_destroy(other);
    puts("shader cache OK");
    return 0;
}
