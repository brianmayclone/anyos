// Shared by the files of Accelerate. Strides are in elements.
#pragma once
#include <CoreFoundation/CoreFoundation.h>
#include <math.h>
typedef long Stride; typedef unsigned long Count;
typedef struct { float real, imag; } Pair;
typedef struct { float *real, *imag; } Split;  // the two parts in arrays of their own
#define EACH for (Count i = 0; i < n; i++)
#define AT(p, s) p[(Stride)i * (s)]
