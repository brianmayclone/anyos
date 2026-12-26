// SPDX-License-Identifier: MIT
#pragma once
// The accounts that Windows code takes for an administrator: root and the one
// of approved installations. Each keeps its own number and its own HKCU. This
// is only what programs are told, the kernel checks every access itself. The
// number is also in kernel/src/task/users/windows_setup.rs.
enum { SETUP_ACCOUNT = 900 };
static inline int administrator(unsigned principal) {
    unsigned uid = principal & 0xffff;
    return !uid || uid == SETUP_ACCOUNT;
}
