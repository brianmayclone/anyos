// Sorting and searching with a function of the program. They are part of the
// program's side, so the comparison is an ordinary call for ARM64 programs too.
#pragma once
#include <stddef.h>
typedef int (*Compare)(const void *, const void *);
typedef int (*CompareWith)(void *, const void *, const void *);
