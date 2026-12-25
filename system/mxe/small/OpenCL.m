// OpenCL without devices. Programs then compute with Metal or by themselves. Its functions beyond these need a device first.
#include <stdint.h>
#include <stddef.h>
enum { NO_DEVICE = -1, BAD_VALUE = -30, BAD_PLATFORM = -32 };
int32_t clGetPlatformIDs(uint32_t n, void **out, uint32_t *count) { if (!count && !out) return BAD_VALUE; if (count) *count = 0; return 0; }
int32_t clGetPlatformInfo(void *p, uint32_t what, size_t n, void *out, size_t *need) { if (need) *need = 0; return BAD_PLATFORM; }
int32_t clGetDeviceIDs(void *p, uint64_t kind, uint32_t n, void **out, uint32_t *count) { if (count) *count = 0; return NO_DEVICE; }
void *clCreateContext(const void *o, uint32_t n, void *const *d, void *call, void *x, int32_t *e) { if (e) *e = BAD_VALUE; return NULL; }
// Programs with compute code built in announce it before they start.
void gclRegisterBlockKernelMap(void *map) { }
