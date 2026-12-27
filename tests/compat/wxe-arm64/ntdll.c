// SPDX-License-Identifier: MIT
// The current process is the only supported termination target.
__declspec(dllimport) int NtTerminateProcess(void *process, int status);

void mainCRTStartup(void) {
    NtTerminateProcess((void *)-1, 42);
    __builtin_trap();
}
