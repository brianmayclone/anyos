// SPDX-License-Identifier: MIT
#pragma once
typedef struct {
    int size;
    const char *name, *disk, *path;
    void *user;
    int file;
    uint16_t date, time, attr, set, index, folder;
    int error;
} CabNotice;
__declspec(dllimport) void *FDICreate(void *(*)(u32), void (*)(void *), int (*)(const char *, int, int),
                                      u32 (*)(int, void *, u32), u32 (*)(int, const void *, u32),
                                      int (*)(int), int (*)(int, int, int), int, int *);
__declspec(dllimport) int FDICopy(void *, const char *, const char *, int, int (*)(int, CabNotice *), void *,
                                  void *);
__declspec(dllimport) int FDIDestroy(void *);
