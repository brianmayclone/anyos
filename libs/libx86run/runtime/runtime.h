// The small C library below the translator. Text and numbers come from musl.
// Everything that musl asks Linux for is here, on top of the host.
#pragma once
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <x86run_system.h>

#ifdef __cplusplus
extern "C" {
#endif

extern const x86_system *host;

int refuse(int error); // sets errno and returns -1
__attribute__((noreturn)) void give_up(const char *why);

// musl also uses some functions by a second name inside of itself.
#define ALIAS(type, inside, name, ...) type inside(__VA_ARGS__) __attribute__((alias(#name)));

#ifdef __cplusplus
}
#endif
