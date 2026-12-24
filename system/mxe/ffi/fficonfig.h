/* Written for MXE: settings for libffi that `configure` would find out. */
#pragma once
#define HAVE_ALLOCA_H 1
#define HAVE_DLFCN_H 1
#define HAVE_INTTYPES_H 1
#define HAVE_MEMCPY 1
#define HAVE_STDINT_H 1
#define HAVE_STDIO_H 1
#define HAVE_STDLIB_H 1
#define HAVE_STRING_H 1
#define HAVE_SYS_STAT_H 1
#define HAVE_SYS_TYPES_H 1
#define HAVE_UNISTD_H 1
#define HAVE_HIDDEN_VISIBILITY_ATTRIBUTE 1
#define HAVE_AS_CFI_PSEUDO_OP 1
#define HAVE_AS_X86_PCREL 1
#define SYMBOL_UNDERSCORE 1
#define SIZEOF_DOUBLE 8
#define SIZEOF_SIZE_T 8
#define STDC_HEADERS 1
// Memory for closures may be written and run.
#define FFI_MMAP_EXEC_WRIT 1
#if defined(__x86_64__)
#define HAVE_LONG_DOUBLE 1
#define SIZEOF_LONG_DOUBLE 16
#else
#define SIZEOF_LONG_DOUBLE 8
#endif
#ifdef LIBFFI_ASM
#define FFI_HIDDEN(name) .private_extern name
#else
#define FFI_HIDDEN __attribute__((visibility("hidden")))
#endif
