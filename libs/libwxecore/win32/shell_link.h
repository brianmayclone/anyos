// SPDX-License-Identifier: MIT
// The ShellLink class of shell32: a shortcut, its texts, its properties and
// its .lnk file.
#pragma once
#include <stdint.h>

int wxe_link_class(const void *id);
typedef struct { uint8_t bytes[16]; } LinkClassId;
uint32_t wxe_link_factory(const void *iid, void **out);

// What a shortcut starts. ARGUMENTS ends with those of the caller.
typedef struct {
    int show;
    uint16_t program[1024], folder[1024], arguments[2048];
} ShortcutStart;
// Texts are UTF-16 if WIDE, else in the ANSI code page. The result is from
// malloc, or NULL with the last error set.
ShortcutStart *wxe_shortcut_start(const void *name, const void *arguments, int wide);
