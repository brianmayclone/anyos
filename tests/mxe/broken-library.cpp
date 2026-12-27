// A plugin that needs a library that nobody has. Its constructor must never run.
#include <unistd.h>
extern "C" int gone(void);
extern "C" int broken() { return gone(); }
__attribute__((constructor)) static void start() { _exit(gone() + 70); }
