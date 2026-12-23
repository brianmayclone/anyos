/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <stdint.h>
#include <sys/cdefs.h>
enum { OSUnknownByteOrder, OSLittleEndian, OSBigEndian };
static inline __int32_t OSHostByteOrder(void) { return OSLittleEndian; }
#define OSSwapInt16(x) __builtin_bswap16(x)
#define OSSwapInt32(x) __builtin_bswap32(x)
#define OSSwapInt64(x) __builtin_bswap64(x)
#define OSSwapHostToLittleInt16(x) ((uint16_t)(x))
#define OSSwapLittleToHostInt16(x) ((uint16_t)(x))
#define OSSwapHostToBigInt16(x) ((uint16_t)__builtin_bswap16(x))
#define OSSwapBigToHostInt16(x) ((uint16_t)__builtin_bswap16(x))
#define OSSwapHostToLittleInt32(x) ((uint32_t)(x))
#define OSSwapLittleToHostInt32(x) ((uint32_t)(x))
#define OSSwapHostToBigInt32(x) ((uint32_t)__builtin_bswap32(x))
#define OSSwapBigToHostInt32(x) ((uint32_t)__builtin_bswap32(x))
#define OSSwapHostToLittleInt64(x) ((uint64_t)(x))
#define OSSwapLittleToHostInt64(x) ((uint64_t)(x))
#define OSSwapHostToBigInt64(x) ((uint64_t)__builtin_bswap64(x))
#define OSSwapBigToHostInt64(x) ((uint64_t)__builtin_bswap64(x))
