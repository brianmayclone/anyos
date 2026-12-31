// SPDX-License-Identifier: MIT
// InstallHinfSection: a command line that installs one section of an INF.
// Drivers of the Windows kernel cannot run on anyOS. A section that brings one
// stores its files and its entry like on Windows without the device. The service
// manager refuses to start it.
#include "dispatcher.h"
typedef struct SetupInf SetupInf;
typedef struct { SetupInf *inf, *current; u32 section, line; } InfContext;
SetupInf *__stdcall SetupOpenInfFileA(const char *, const char *, u32, u32 *);
void __stdcall SetupCloseInfFile(SetupInf *);
int __stdcall SetupFindFirstLineA(SetupInf *, const char *, const char *, InfContext *);
int __stdcall SetupInstallFromInfSectionA(uintptr_t, SetupInf *, const char *, u32, uintptr_t, const char *, u32,
                                          void *, void *, uintptr_t, void *);
u32 wxe_inf_services(SetupInf *, const char *, int);
u32 __stdcall GetLastError(void);
int __stdcall WideCharToMultiByte(u32, u32, const u16 *, int, char *, int, const char *, int *);
void __stdcall OutputDebugStringA(const char *);
enum { SECTION = 128, LINE = 512, REGISTRY_AND_FILES = 4 | 16 };

static unsigned hinf_append(char *out, unsigned at, const char *text) {
    while (*text && at < SECTION + 31) out[at++] = *text++;
    out[at] = 0;
    return at;
}

// "Section Mode Path". The path is the rest of the line and may have spaces.
// The mode only tells when to restart, which is up to the user here.
void WIN(InstallHinfSectionA, 16) InstallHinfSectionA(uintptr_t window, uintptr_t module, const char *line, int show) {
    (void)module; (void)show;
    char name[SECTION + 32];
    unsigned n = 0;
    if (!line) return;
    while (*line == ' ') ++line;
    while (*line && *line != ' ' && n < SECTION) name[n++] = *line++;
    if (!n || *line != ' ') return;
    while (*line == ' ') ++line;
    if (*line < '0' || *line > '9') return;
    while (*line >= '0' && *line <= '9') ++line;
    while (*line == ' ') ++line;
    SetupInf *inf = SetupOpenInfFileA(line, NULL, 2, NULL);
    if ((uintptr_t)inf == UINTPTR_MAX) return;
    static const char *const kinds[] = {".NTamd64", ".NT", ""};
    InfContext found;
    for (unsigned i = 0; i < sizeof kinds / sizeof *kinds; ++i) {
        unsigned end = hinf_append(name, n, kinds[i]);
        if (!SetupFindFirstLineA(inf, name, NULL, &found)) continue;
        hinf_append(name, end, ".Services");
        // Read the services first, so a refused one leaves nothing behind.
        u32 error = wxe_inf_services(inf, name, 0);
        name[end] = 0;
        if (!error && !SetupInstallFromInfSectionA(window, inf, name, REGISTRY_AND_FILES, 0, NULL, 0, NULL, NULL, 0, NULL))
            error = GetLastError();
        hinf_append(name, end, ".Services");
        if (!error) error = wxe_inf_services(inf, name, 1);
        if (error) OutputDebugStringA("[wxe] setupapi: a section of an INF was not installed\n");
        SetLastError(error);
        break;
    }
    SetupCloseInfFile(inf);
}
void WIN(InstallHinfSectionW, 16) InstallHinfSectionW(uintptr_t window, uintptr_t module, const u16 *line, int show) {
    char text[LINE];
    if (line && WideCharToMultiByte(0, 0, line, -1, text, LINE, NULL, NULL)) InstallHinfSectionA(window, module, text, show);
}
