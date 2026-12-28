/* The table for WXE, where the translator is a program without DLLs. */
#ifndef X86RUN_WINDOWS_H
#define X86RUN_WINDOWS_H
#include <x86run_system.h>

const x86_system *x86_windows(void);

/* For the fault handler, before x86_fault: whether the address is one where
 * code gets written, and the memory for it is there now. */
int x86_windows_code(uint64_t address);
#endif
