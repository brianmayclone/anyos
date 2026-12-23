/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#ifdef __cplusplus
#define __BEGIN_DECLS extern "C" {
#define __END_DECLS }
#else
#define __BEGIN_DECLS
#define __END_DECLS
#endif
#define __CONCAT(a, b) a##b
#define __STRING(x) #x
#define __dead2 __attribute__((__noreturn__))
#define __pure2 __attribute__((__const__))
#define __printflike(f, a) __attribute__((__format__(__printf__, f, a)))
#define __scanflike(f, a) __attribute__((__format__(__scanf__, f, a)))
/* Programs built for macOS 10.5 and later use these variants. */
#define __DARWIN_ALIAS(name)
#if defined(__x86_64__)
#define __DARWIN_INODE64(name) __asm("_" #name "$INODE64")
#define __DARWIN_EXTSN(name) __asm("_" #name "$DARWIN_EXTSN")
#else
#define __DARWIN_INODE64(name)
#define __DARWIN_EXTSN(name) __asm("_" #name "$DARWIN_EXTSN")
#endif
