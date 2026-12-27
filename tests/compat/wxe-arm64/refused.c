// SPDX-License-Identifier: MIT
// A program whose library does not want to start. It must end with
// STATUS_DLL_INIT_FAILED before its first instruction.
#include "library.h"
__declspec(dllimport) State *wxe_state(void);
__declspec(dllimport) __declspec(noreturn) void ExitProcess(DWORD);

void mainCRTStartup(void) { ExitProcess(wxe_state()->mains[1] ? 50 : 51); }
