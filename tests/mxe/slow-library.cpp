// A library that needs time before it can be used. Two threads load it at once.
#include <dlfcn.h>
#include <unistd.h>
static int ready;
extern "C" int slow_ready() { return ready; }
// A constructor may load libraries itself.
__attribute__((constructor)) static void start() { usleep(300000); ready = dlopen("/usr/lib/libz.1.dylib", RTLD_NOW) ? 1 : 2; }
