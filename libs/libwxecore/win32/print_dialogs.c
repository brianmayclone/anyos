// SPDX-License-Identifier: MIT
// COMDLG32 and GDI32: printing. WXE has no printers yet, see winspool64.c. The
// dialogs say so and answer as if the user had cancelled, so a program goes on
// with its document.
#include "control_kit.h"
u32 __stdcall MessageBoxW(uintptr_t, const u16 *, const u16 *, u32);
enum { NO_WARNING = 0x80, RETURN_DEFAULT = 0x400, NO_PRINTER = 1801 };
enum { DIALOG = sizeof(uintptr_t) == 8 ? 120 : 66, PAGES = sizeof(uintptr_t) == 8 ? 128 : 84, SHEET = sizeof(uintptr_t) == 8 ? 136 : 84 };
typedef struct { u32 size; uintptr_t owner, mode, names, dc; u32 flags; } Request;
typedef struct { u32 size; uintptr_t owner, mode, names; u32 flags; } PageRequest;
typedef struct { u32 size; uintptr_t owner, mode, names, dc; u32 flags, flags2, exclusion, ranges, most; void *range;
                 u32 low, high, copies; uintptr_t module; const void *template; void *callback; u32 sheets; void *sheet;
                 u32 start, result; } SheetRequest;
_Static_assert(offsetof(Request, flags) == (sizeof(uintptr_t) == 8 ? 40 : 20), "PRINTDLG");
_Static_assert(sizeof(SheetRequest) == SHEET, "PRINTDLGEX");

static void explain(uintptr_t owner, u32 flags) {
    if (!(flags & (NO_WARNING | RETURN_DEFAULT)))
        MessageBoxW(owner, L"No printer is set up for Windows programs. The document stays open.", L"Print", 0x40);
}
int WIN(PrintDlgW, 4) PrintDlgW(Request *r) {
    if (r && r->size == DIALOG) explain(r->owner, r->flags);
    return 0;
}
int WIN(PrintDlgA, 4) PrintDlgA(Request *r) { return PrintDlgW(r); }
int WIN(PageSetupDlgW, 4) PageSetupDlgW(PageRequest *r) {
    if (r && r->size == PAGES) explain(r->owner, r->flags);
    return 0;
}
int WIN(PageSetupDlgA, 4) PageSetupDlgA(PageRequest *r) { return PageSetupDlgW(r); }
u32 WIN(PrintDlgExW, 4) PrintDlgExW(SheetRequest *r) {
    if (!r || r->size != sizeof *r) return 0x80070057u;
    explain(r->owner, r->flags);
    r->result = 0; // PD_RESULT_CANCEL
    return 0;
}
u32 WIN(PrintDlgExA, 4) PrintDlgExA(SheetRequest *r) { return PrintDlgExW(r); }

int WIN(StartDocW, 8) StartDocW(uintptr_t dc, const void *info) { return (void)dc, (void)info, SetLastError(NO_PRINTER), -1; }
#ifdef _WIN64
int WIN(StartDocA, 8) StartDocA(uintptr_t dc, const void *info) { return StartDocW(dc, info); }
#endif
