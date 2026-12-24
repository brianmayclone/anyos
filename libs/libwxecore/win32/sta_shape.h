// SPDX-License-Identifier: MIT
// Vtables of proxies between the apartments of a PE32 process. The threads
// share memory, so a call can pass its stack words on unchanged, apart from
// interface pointers and VARIANTs. The descriptions come from type libraries,
// see src/apartment_abi.rs.
#pragma once
#include "runtime.h"

enum { STA_WORDS = 64, STA_NOTES = 8, STA_SLOTS = 256 };
enum {
    STA_IN_INTERFACE = 1,
    STA_OUT_INTERFACE,
    STA_OUT_REQUESTED, // the word "other" points to the IID
    STA_IN_VARIANT,
    STA_IN_VARIANT_POINTER,
    STA_OUT_VARIANT,
    STA_CHANGED_VARIANT,
    STA_VARIANT_ARRAY, // "other" has the bits below
};
enum { STA_ARRAY_POINTER = 1, STA_ARRAY_IN = 2, STA_ARRAY_OUT = 4 };
typedef struct {
    u8 word, kind, other, reserved, iid[16];
} StaNote;
typedef struct {
    u8 words, callable, count, reserved; // words excluding "this"
    const StaNote *notes;
} StaMethod;
typedef struct {
    u16 first, slots; // 3 after IUnknown, 7 after IDispatch
    StaMethod methods[]; // from the first slot on
} StaShape;

// IEnumVARIANT, which belongs to the system. Next is described for one element.
extern const StaShape wxe_sta_enum_variant;
enum { STA_ENUM_NEXT = 3 };

// The description of an interface, or NULL. It stays valid.
const StaShape *wxe_sta_shape(const void *iid);

// Entry points that find their method by slot and remove its arguments.
extern void *const wxe_sta_entries[STA_SLOTS];

// Implemented by the proxies. "frame" starts with "this". Sets the number of
// argument words behind it.
u32 __cdecl wxe_sta_enter(u32 slot, u32 *frame, u32 *words);

// Calls a stdcall function with "count" words from "args".
u32 __cdecl wxe_sta_raw_call(void *function, const u32 *args, u32 count);
