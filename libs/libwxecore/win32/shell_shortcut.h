// SPDX-License-Identifier: MIT
// ShellExecute on a shortcut starts the program that the shortcut leads to,
// with its arguments, folder and window. Included by children.c.
#pragma once
#include "shell_link.h"
void free(void *);

static int execute(ShellInfo *info, int wide);
static int open_shortcut(ShellInfo *info, const void *file, int wide) {
    ShortcutStart *start = wxe_shortcut_start(file, info->parameters, wide);
    if (!start) {
        u32 error = GetLastError();
        return shell_error(info, error, error == 2 || error == 3 ? error : 31);
    }
    u32 length = 0;
    while (start->program[length]) ++length;
    ShellInfo next = {.size = sizeof next, .mask = info->mask & 0x40, .owner = info->owner, .file = start->program,
                      .verb = info->verb && shell_equal(info->verb, 0, wide, "runas") ? L"runas" : NULL,
                      .parameters = start->arguments, .directory = *start->folder ? start->folder : NULL,
                      .show = start->show == 1 ? info->show : start->show};
    // A shortcut to a shortcut could lead to itself.
    int ok = length > 4 && shell_equal(start->program, length - 4, 1, ".lnk") ? shell_error(&next, 1155, 31) : execute(&next, 1);
    info->instance = next.instance;
    info->process = next.process;
    free(start);
    return ok;
}
