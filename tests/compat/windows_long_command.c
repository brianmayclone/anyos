// SPDX-License-Identifier: MIT
// A command line of almost 32767 characters reaches the new process whole,
// in GetCommandLine, CommandLineToArgvW and the arguments of the CRT.
typedef unsigned long long u64;
typedef unsigned u32;
typedef unsigned short u16;
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(u32);
IMPORT u16 *GetCommandLineW(void);
IMPORT char *GetCommandLineA(void);
IMPORT u32 GetModuleFileNameW(u64, u16 *, u32);
IMPORT int CreateProcessW(const u16 *, u16 *, void *, void *, int, u32, void *, const u16 *, void *, void *);
IMPORT u32 WaitForSingleObject(u64, u32);
IMPORT int GetExitCodeProcess(u64, u32 *);
IMPORT u16 **CommandLineToArgvW(const u16 *, int *);
IMPORT int *__p___argc(void);
IMPORT char ***__p___argv(void);
IMPORT u16 ***__p___wargv(void);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)
enum { WORDS = 200, LENGTH = 150 };
static u16 line[32768], image[512];

// Word i consists of LENGTH - 1 times the same letter.
static int right(const void *word, int wide, int i) {
    for (int k = 0; k < LENGTH; ++k) {
        u32 c = wide ? ((const u16 *)word)[k] : ((const unsigned char *)word)[k];
        if (c != (k == LENGTH - 1 ? 0u : 'a' + (u32)i % 26)) return 0;
    }
    return 1;
}
static void child(const u16 *text) {
    int n = 0, narrow = 0;
    while (text[n]) ++n;
    const char *ansi = GetCommandLineA();
    while (ansi[narrow]) ++narrow;
    CHECK(10, n > WORDS * LENGTH && narrow == n);
    int argc = 0;
    u16 **words = CommandLineToArgvW(text, &argc);
    CHECK(11, words && argc == WORDS + 1);
    CHECK(12, *__p___argc() == WORDS + 1);
    char **argv = *__p___argv();
    u16 **wargv = *__p___wargv();
    CHECK(13, argv && wargv && !argv[WORDS + 1] && !wargv[WORDS + 1]);
    for (int i = 0; i < WORDS; ++i)
        CHECK(14, right(words[i + 1], 1, i) && right(argv[i + 1], 0, i) && right(wargv[i + 1], 1, i));
    ExitProcess(77);
}
void mainCRTStartup(void) {
    const u16 *text = GetCommandLineW();
    int n = 0;
    while (text[n]) ++n;
    // Any argument marks the new process, so that it never starts another.
    for (int i = 0; i + 4 < n; ++i)
        if (text[i] == ' ' && text[i + 1] == 'a' && text[i + 2] == 'a' && text[i + 3] == 'a' && text[i + 4] == 'a') child(text);
    CHECK(1, GetModuleFileNameW(0, image, 512));
    n = 0;
    line[n++] = '"';
    for (int i = 0; image[i]; ++i) line[n++] = image[i];
    line[n++] = '"';
    for (int i = 0; i < WORDS; ++i) {
        line[n++] = ' ';
        for (int k = 1; k < LENGTH; ++k) line[n++] = (u16)('a' + i % 26);
    }
    u64 startup[13] = {104}, process[3] = {0};
    CHECK(2, CreateProcessW(0, line, 0, 0, 0, 0, 0, 0, startup, process));
    u32 code = 0;
    CHECK(3, WaitForSingleObject(process[0], 20000) == 0 && GetExitCodeProcess(process[0], &code));
    ExitProcess(code == 77 ? 0 : code ? code : 4);
}
