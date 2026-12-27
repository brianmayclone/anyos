// axe-arm64 PROGRAM ARGUMENTS: runs an ARM64 program of an app, the first
// argument is its name. See native/programs.cpp.
#include <cstdio>
#if defined(__aarch64__)
#include <unistd.h>
#else
#include <dlfcn.h>
#endif

int main(int argc, char** argv) {
  if (argc < 3) return 127;
#if defined(__aarch64__)
  execv(argv[1], argv + 2);
  perror(argv[1]);
  return 127;
#else
  void* bridge = dlopen("/system/lib64/libaxebridge.so", RTLD_NOW);
  const auto run = bridge ? reinterpret_cast<int (*)(const char*, int, char**)>(dlsym(bridge, "axe_run_program")) : nullptr;
  if (!run) return fprintf(stderr, "%s\n", dlerror()), 127;
  return run(argv[1], argc - 2, argv + 2);
#endif
}
