// SPDX-License-Identifier: MIT
// Methods of COM interfaces that only return a fixed value. In a 32-bit program
// the method removes its arguments from the stack, so their number matters: it
// is part of the name and counts `this` and each 32-bit word of a value.
#pragma once
#include <stdint.h>
typedef uintptr_t StubArg;
#define COM_STUBS(name, value)                                                                                         \
    __attribute__((unused)) static uint32_t name##1(StubArg a) { return (void)a, (uint32_t)(value); }                                   \
    __attribute__((unused)) static uint32_t name##2(StubArg a, StubArg b) { return (void)a, (void)b, (uint32_t)(value); }               \
    __attribute__((unused)) static uint32_t name##3(StubArg a, StubArg b, StubArg c) { return (void)a, (void)b, (void)c, (uint32_t)(value); } \
    __attribute__((unused)) static uint32_t name##4(StubArg a, StubArg b, StubArg c, StubArg d) {                                       \
        return (void)a, (void)b, (void)c, (void)d, (uint32_t)(value);                                                  \
    }                                                                                                                  \
    __attribute__((unused)) static uint32_t name##5(StubArg a, StubArg b, StubArg c, StubArg d, StubArg e) {                            \
        return (void)a, (void)b, (void)c, (void)d, (void)e, (uint32_t)(value);                                         \
    }                                                                                                                  \
    __attribute__((unused)) static uint32_t name##7(StubArg a, StubArg b, StubArg c, StubArg d, StubArg e, StubArg f, StubArg g) {      \
        return (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, (uint32_t)(value);                       \
    }                                                                                                                  \
    __attribute__((unused)) static uint32_t name##8(StubArg a, StubArg b, StubArg c, StubArg d, StubArg e, StubArg f, StubArg g, StubArg h) { \
        return (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, (void)h, (uint32_t)(value);              \
    }                                                                                                                  \
    __attribute__((unused)) static uint32_t name##9(StubArg a, StubArg b, StubArg c, StubArg d, StubArg e, StubArg f, StubArg g, StubArg h, \
                                   StubArg i) {                                                                        \
        return (void)a, (void)b, (void)c, (void)d, (void)e, (void)f, (void)g, (void)h, (void)i, (uint32_t)(value);     \
    }
