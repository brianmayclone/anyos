// SPDX-License-Identifier: MIT
// Settings of serial ports for PE32+. WXE has no serial ports: COM1 and its
// relatives cannot be opened, so every handle given here is something else.
#include "dispatcher.h"
static int no_port(void) {
    SetLastError(1); // ERROR_INVALID_FUNCTION, as Windows says for a file
    return 0;
}
#define PORT_CALL1(name) int WIN(name, 4) name(uintptr_t h) { return (void)h, no_port(); }
#define PORT_CALL2(name) int WIN(name, 8) name(uintptr_t h, void *settings) { return (void)h, (void)settings, no_port(); }
PORT_CALL1(SetCommBreak)
PORT_CALL1(ClearCommBreak)
PORT_CALL2(GetCommState)
PORT_CALL2(SetCommState)
PORT_CALL2(GetCommTimeouts)
PORT_CALL2(SetCommTimeouts)
