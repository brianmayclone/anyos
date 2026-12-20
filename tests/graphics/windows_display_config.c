// SPDX-License-Identifier: MIT
#include <windows.h>
#include "windows_display_config.h"

void mainCRTStartup(void) {
    test_display_config(NULL);
    ExitProcess(0);
}
