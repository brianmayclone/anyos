/* What the C sources of CLAPACK expect from their translator. Integers have 32
 * bits, as in Accelerate; the original header takes long. */
#pragma once
#include <math.h>
#include <string.h>
typedef int integer, logical, ftnlen, ftnint, flag; typedef unsigned uinteger; typedef char *address; typedef short shortint, shortlogical; typedef char logical1, integer1;
typedef float real; typedef double doublereal, E_f; typedef struct { real r, i; } complex; typedef struct { doublereal r, i; } doublecomplex;
#define TRUE_ 1
#define FALSE_ 0
#define Extern extern
#define VOID void
#undef abs
#define abs(x) ((x) >= 0 ? (x) : -(x))
#define dabs(x) (doublereal)abs(x)
#define min(a, b) ((a) <= (b) ? (a) : (b))
#define max(a, b) ((a) >= (b) ? (a) : (b))
#define dmin(a, b) (doublereal)min(a, b)
#define dmax(a, b) (doublereal)max(a, b)
#define bit_test(a, b) ((a) >> (b) & 1)
typedef logical (*L_fp)(); typedef int (*U_fp)(), (*S_fp)(); typedef integer (*I_fp)(); typedef real (*R_fp)(); typedef doublereal (*D_fp)(), (*E_fp)();
typedef void C_f, Z_f, H_f;
