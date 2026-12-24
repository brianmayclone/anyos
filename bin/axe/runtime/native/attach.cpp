// Threads of the media services drop Java objects.
//
// On Android those services live in other processes. Here a sound thread can be
// the last to hold a Binder object that is written in Java. Its destructor in
// libandroid_runtime takes for granted that the thread is known to the Java
// machine, and would follow a null pointer.

#include "attach.h"

#include <jni.h>
#include <link.h>
#include <string.h>

namespace {
JNIInvokeInterface table;
jint (*real)(JavaVM *, void **, jint);
char *begin, *end;  // the code of libandroid_runtime

// A thread must sign off before it ends.
struct Attached {
  JavaVM *vm = nullptr;
  ~Attached() { if (vm) vm->DetachCurrentThread(); }
};
thread_local Attached attached;

jint get_env(JavaVM *vm, void **env, jint version) {
  const jint result = real(vm, env, version);
  const auto caller = (char *)__builtin_return_address(0);
  if (result != JNI_EDETACHED || caller < begin || caller >= end) return result;
  JNIEnv *e = nullptr;
  if (vm->AttachCurrentThreadAsDaemon(&e, nullptr) != JNI_OK) return result;
  attached.vm = vm;
  *env = e;
  return JNI_OK;
}
}  // namespace

void axe_attach(JavaVM *vm) {
  dl_iterate_phdr([](dl_phdr_info *info, size_t, void *) {
    if (!info->dlpi_name || !strstr(info->dlpi_name, "/libandroid_runtime.so")) return 0;
    for (int i = 0; i < info->dlpi_phnum; i++) {
      const auto &part = info->dlpi_phdr[i];
      if (part.p_type != PT_LOAD || !(part.p_flags & PF_X)) continue;
      begin = (char *)info->dlpi_addr + part.p_vaddr;
      end = begin + part.p_memsz;
    }
    return 1;
  }, nullptr);
  if (!begin) return;
  table = *vm->functions;
  real = table.GetEnv;
  table.GetEnv = get_env;
  vm->functions = &table;
}
