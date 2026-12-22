// SPDX-License-Identifier: MIT
// SMBIOS data of the machine through GetSystemFirmwareTable.
#include <stdint.h>
#include <stddef.h>
#define IMPORT(type) __declspec(dllimport) type __stdcall
IMPORT(void) ExitProcess(unsigned);
IMPORT(unsigned) GetLastError(void);
IMPORT(unsigned) GetSystemFirmwareTable(unsigned, unsigned, void *, unsigned);
IMPORT(unsigned) EnumSystemFirmwareTables(unsigned, void *, unsigned);
static uint8_t data[65536];
void mainCRTStartup(void) {
    const unsigned smbios = 0x52534d42;
    unsigned id = 7, size = GetSystemFirmwareTable(smbios, 0, NULL, 0);
    if (!size) ExitProcess(1);
    if (GetLastError() != 122 || size > sizeof data) ExitProcess(2);
    data[size - 1] = data[size] = 0xa5;
    if (GetSystemFirmwareTable(smbios, 0, data, size - 1) != size || data[size - 1] != 0xa5) ExitProcess(3);
    if (GetSystemFirmwareTable(smbios, 0, data, size) != size || data[size] != 0xa5) ExitProcess(4);
    if (data[1] < 2 || *(uint32_t *)(data + 4) != size - 8) ExitProcess(5);
    // Walk the structures; system information (1) and the end mark must exist.
    int system = 0, end = 0;
    for (unsigned at = 8; at + 4 <= size && !end;) {
        uint8_t type = data[at], length = data[at + 1];
        if (length < 4 || at + length + 2 > size) ExitProcess(6);
        system |= type == 1;
        end = type == 127;
        for (at += length; at + 2 <= size && (data[at] || data[at + 1]); at++) {}
        at += 2;
    }
    if (!system || !end) ExitProcess(7);
    if (EnumSystemFirmwareTables(smbios, &id, 4) != 4 || id) ExitProcess(8);
    if (GetSystemFirmwareTable(0x12345678, 0, data, size) || GetLastError() != 1) ExitProcess(9);
    ExitProcess(0);
}
