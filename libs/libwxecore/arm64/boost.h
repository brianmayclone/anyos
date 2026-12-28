// SPDX-License-Identifier: MIT
// anyOS does not dynamically boost priorities. Preserve the requested
// policy for current-process callers without changing the scheduler.
static _Atomic(int) boost_disabled;
EXPORT int SetProcessPriorityBoost(uintptr_t process, int disabled) {
    if (!own_process(process)) return reject(6);
    boost_disabled = !!disabled;
    return 1;
}
EXPORT int GetProcessPriorityBoost(uintptr_t process, int *disabled) {
    if (!own_process(process)) return reject(6);
    if (!disabled) return reject(87);
    *disabled = boost_disabled;
    return 1;
}
