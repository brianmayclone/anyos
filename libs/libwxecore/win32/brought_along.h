// SPDX-License-Identifier: MIT
// Included by runtime.c.
// Programs bring this library along with more functions than the runtime has.
// Their file wins, as for imports: see installable() in the kernel's pe32.rs.
static int brought_along(const char *name) { return equals(name, "dbghelp.dll"); }
static u32 own_module(const char *name) {
    const u32 module = brought_along(name) ? wxe_call(0x100, U(name), 0, 0, 0) : 0;
    return application_module(module) ? module : 0;
}
// The same for a name as the program gives it, with or without its ending.
static int names_brought_along(const void *raw, int wide) {
    char name[16];
    u32 i = 0, dot = 0;
    for (; i < 11; ++i) {
        const u32 ch = wide ? ((const u16 *)raw)[i] : ((const u8 *)raw)[i];
        if (!ch) break;
        name[i] = (char)(ch >= 'A' && ch <= 'Z' ? ch + 32 : ch);
        dot |= ch == '.';
    }
    if (i == 11 && (wide ? ((const u16 *)raw)[i] : ((const u8 *)raw)[i])) return 0;
    for (u32 j = 0; !dot && i < 12 && j < 4; ++j) name[i++] = ".dll"[j];
    name[i] = 0;
    return brought_along(name);
}
