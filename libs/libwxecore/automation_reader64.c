// SPDX-License-Identifier: MIT
// PE64 COM runs in wxegdi. It only needs the resource and pipe imports,
// not the MSI database, client registry or installer entry points.
#include <stddef.h>
#include <stdint.h>

#define IMPORT __declspec(dllimport)
typedef unsigned char Byte;
IMPORT int ReadFile(uintptr_t, void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(uintptr_t);
IMPORT unsigned WxePipe(unsigned *, unsigned);
IMPORT unsigned WxeMsiStart(unsigned, unsigned);

#include "msi_io.h"
#include "automation_reader.h"
