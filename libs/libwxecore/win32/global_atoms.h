// SPDX-License-Identifier: MIT
// Use the caller's ACP only at the ANSI boundary. Both ABIs share the
// kernel's per-user table and the integer atom encoding.
#ifdef _M_IX86
#define ATOM_API(name, bytes) WIN(name, bytes)
static unsigned WxeGlobalAtom(unsigned op, uintptr_t a, uintptr_t b, unsigned c) {
    return wxe_call(0x2c3, op, a, b, c);
}
#else
#define ATOM_API(name, bytes) EXPORT
IMPORT unsigned WxeGlobalAtom(unsigned, uintptr_t, uintptr_t, unsigned);
IMPORT int WideCharToMultiByte(unsigned, unsigned, const uint16_t *, int,
                               char *, int, const char *, int *);
#endif

static uint16_t ansi_atom(unsigned op, const char *name) {
    uint16_t wide[256];
    if ((uintptr_t)name <= UINT16_MAX)
        return WxeGlobalAtom(op, (uintptr_t)name, 0, 0);
    if (!MultiByteToWideChar(0, 0, name, -1, wide, 256))
        return 0;
    return WxeGlobalAtom(op, (uintptr_t)wide, 0, 0);
}
uint16_t ATOM_API(GlobalAddAtomA, 4) GlobalAddAtomA(const char *s) { return ansi_atom(1, s); }
uint16_t ATOM_API(GlobalFindAtomA, 4) GlobalFindAtomA(const char *s) { return ansi_atom(2, s); }
uint16_t ATOM_API(GlobalAddAtomW, 4) GlobalAddAtomW(const uint16_t *s) {
    return WxeGlobalAtom(1, (uintptr_t)s, 0, 0);
}
uint16_t ATOM_API(GlobalFindAtomW, 4) GlobalFindAtomW(const uint16_t *s) {
    return WxeGlobalAtom(2, (uintptr_t)s, 0, 0);
}
uint16_t ATOM_API(GlobalDeleteAtom, 4) GlobalDeleteAtom(uint16_t atom) {
    return WxeGlobalAtom(3, atom, 0, 0);
}
unsigned ATOM_API(GlobalGetAtomNameW, 12) GlobalGetAtomNameW(uint16_t id, uint16_t *out, int size) {
    return WxeGlobalAtom(4, id, (uintptr_t)out, size);
}
#include "local_atoms.h"
static unsigned atom_name_ansi(uint16_t id, char *out, int size, int local) {
    if (!out || size <= 0) {
        SetLastError(87);
        return 0;
    }
    uint16_t wide[256];
    unsigned n = local ? GetAtomNameW(id, wide, 256) : GlobalGetAtomNameW(id, wide, 256);
    if (!n)
        return 0;
    char bytes[1024];
    int count = WideCharToMultiByte(0, 0, wide, n, bytes, sizeof bytes, NULL, NULL);
    if (count >= size)
        count = size - 1;
    for (int i = 0; i < count; ++i)
        out[i] = bytes[i];
    out[count] = 0;
    return count;
}
unsigned ATOM_API(GlobalGetAtomNameA, 12) GlobalGetAtomNameA(uint16_t id, char *out, int size) {
    return atom_name_ansi(id, out, size, 0);
}
unsigned ATOM_API(GetAtomNameA, 12) GetAtomNameA(uint16_t id, char *out, int size) {
    return atom_name_ansi(id, out, size, 1);
}
#undef ATOM_API
