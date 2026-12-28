// What the replacements for services of Android share.
#pragma once
#include <stdint.h>

#include "returned.h"

#define EXPORT extern "C" __attribute__((visibility("default")))
#define V __attribute__((visibility("default")))

enum : int64_t { FRAME = 16666667 };  // Nanoseconds.

extern "C" void ref_init(void *) __asm__("_ZN7android7RefBaseC2Ev");
extern "C" void ref_acquire(const void *base, const void *owner) __asm__("_ZNK7android7RefBase9incStrongEPKv");
extern "C" void ref_release(const void *base, const void *owner) __asm__("_ZNK7android7RefBase9decStrongEPKv");

// This object has the layout of a RefBase object and a table of methods.
struct tube;
struct connection { void **table; tube *channel; void *base[2]; };

void hold(void *object);
// The object with one more reference, for the caller. It may be null.
strong held(void *object);
void *symbol(const char *library, const char *name);
// A native service by its name. Starts it if this process has it.
void lookup(void **out, const char16_t *name);
// The log keeps going to where stderr is now.
void keep_log();
