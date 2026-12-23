// The private part of dyld's interface that CoreFoundation uses.
#pragma once
#include <mach-o/dyld.h>
#include <dlfcn.h>
static inline const char *dyld_image_path_containing_address(const void *p) { Dl_info i; return dladdr(p, &i) ? i.dli_fname : 0; }
