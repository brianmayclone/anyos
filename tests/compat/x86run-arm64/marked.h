#pragma once
#include "x86run_system.h"

#define MARK 0x1818181818181818ul

void mark(void);
int mark_kept(void);
/* From now on there is memory only so many times more. */
void mark_memory(int times);
const x86_system *marked(const x86_system *system);
