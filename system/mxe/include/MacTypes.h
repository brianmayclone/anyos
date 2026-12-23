/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#define __MACTYPES__
typedef unsigned char UInt8, Byte; typedef signed char SInt8; typedef uint16_t UInt16; typedef int16_t SInt16; typedef uint32_t UInt32; typedef int32_t SInt32;
typedef uint64_t UInt64; typedef int64_t SInt64; typedef unsigned char Boolean; typedef float Float32; typedef double Float64;
typedef SInt32 Fixed, Fract, OSStatus; typedef SInt16 OSErr; typedef UInt32 FourCharCode, OSType, ResType, OptionBits, ItemCount, ByteCount, UTF32Char, UniCharCount32; typedef OSType *OSTypePtr;
typedef unsigned long UniCharCount; typedef UInt16 UniChar, UTF16Char; typedef UInt8 UTF8Char; typedef char *Ptr, **Handle; typedef long Size;
typedef unsigned char Str255[256], Str63[64], Str31[32], *StringPtr; typedef const unsigned char *ConstStringPtr, *ConstStr255Param; typedef Str63 StrFileName; typedef SInt16 LangCode, RegionCode, ScriptCode;
typedef struct UnsignedWide { UInt32 lo, hi; } UnsignedWide; typedef UnsignedWide AbsoluteTime;
typedef struct ProcessSerialNumber { UInt32 highLongOfPSN, lowLongOfPSN; } ProcessSerialNumber;
typedef struct Point { short v, h; } Point; typedef struct Rect { short top, left, bottom, right; } Rect;
enum { noErr = 0 };
