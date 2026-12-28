#pragma once
#include "x86run_system.h"

#define MARK 0x1818181818181818ul

void mark(void);
int mark_kept(void);
const x86_system *marked(const x86_system *system);
