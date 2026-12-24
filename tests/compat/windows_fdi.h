// SPDX-License-Identifier: MIT
#pragma once
typedef struct {
    int size;
    const char *name, *disk, *path;
    void *user;
    intptr_t file;
    uint16_t date, time, attr, set, index, folder;
    int error;
} CabNotice;
__declspec(dllimport) void *FDICreate(void *(*)(uint32_t), void (*)(void *), intptr_t (*)(const char *, int, int),
                                      uint32_t (*)(intptr_t, void *, uint32_t), uint32_t (*)(intptr_t, const void *, uint32_t),
                                      int (*)(intptr_t), int (*)(intptr_t, int, int), int, int *);
__declspec(dllimport) int FDICopy(void *, const char *, const char *, int, intptr_t (*)(int, CabNotice *), void *,
                                  void *);
__declspec(dllimport) int FDIDestroy(void *);
