// SPDX-License-Identifier: MIT
// Win64 startup for an IL-only AnyCPU process. The kernel supplies the original
// image path and command line. The optional runtime lives in the Windows tree;
// never look up the provider in an application's directory or the current path.
#include <stdint.h>
#define API __declspec(dllimport)
API uintptr_t LoadLibraryA(const char *);
API void *GetProcAddress(uintptr_t, const char *);
API const uint16_t *GetCommandLineW(void);
API int WideCharToMultiByte(unsigned, unsigned, const uint16_t *, int,
                           char *, int, const char *, int *);
API uintptr_t GetStdHandle(unsigned);
API int WriteFile(uintptr_t, const char *, unsigned, unsigned *, void *);
API __declspec(noreturn) void ExitProcess(unsigned);

static __declspec(noreturn) void failure(const char *message, unsigned status) {
    unsigned length = 0, written;
    while (message[length]) ++length;
    WriteFile(GetStdHandle(-12), message, length, &written, 0);
    ExitProcess(status);
}

void mainCRTStartup(void) {
    uintptr_t shell = LoadLibraryA("C:\\Windows\\System32\\shell32.dll");
    uint16_t **(*split)(const uint16_t *, int *) = GetProcAddress(shell, "CommandLineToArgvW");
    int count = 0;
    uint16_t **wide = split ? split(GetCommandLineW(), &count) : 0;
    if (!wide || count < 1 || count > 32768)
        failure("WXE: invalid managed command line\n", 87);
    // Upper bounds for a Windows command line after UTF-8 conversion.
    static char data[32768 * 3];
    static char *argv[32769];
    int used = 0;
    for (int i = 0; i < count; ++i) {
        argv[i] = data + used;
        if (used == sizeof data) failure("WXE: command line too long\n", 87);
        int n = WideCharToMultiByte(65001, 0, wide[i], -1, argv[i], sizeof data - used, 0, 0);
        if (n <= 0) failure("WXE: invalid managed argument\n", 87);
        used += n;
    }

    uintptr_t m = LoadLibraryA("C:\\Windows\\Mono\\bin\\libmono-2.0-x86_64.dll");
    if (!m) failure("WXE: Win64 Mono runtime missing in C:\\Windows\\Mono\n", 126);
    void (*dirs)(const char *, const char *) = GetProcAddress(m, "mono_set_dirs");
    void (*parse)(const char *) = GetProcAddress(m, "mono_config_parse");
    void *(*init)(const char *, const char *) = GetProcAddress(m, "mono_jit_init_version");
    void *(*open)(void *, const char *) = GetProcAddress(m, "mono_domain_assembly_open");
    int (*exec)(void *, void *, int, char **) = GetProcAddress(m, "mono_jit_exec");
    void (*cleanup)(void *) = GetProcAddress(m, "mono_jit_cleanup");
    if (!dirs || !parse || !init || !open || !exec || !cleanup)
        failure("WXE: incomplete Mono embedding API\n", 127);
    dirs("C:\\Windows\\Mono\\lib", "C:\\Windows\\Mono\\etc");
    parse(0);
    void *domain = init(argv[0], "v4.0.30319");
    if (!domain) failure("WXE: cannot initialize managed runtime\n", 1114);
    void *assembly = open(domain, argv[0]);
    if (!assembly) {
        cleanup(domain);
        failure("WXE: cannot open managed assembly\n", 193);
    }
    int status = exec(domain, assembly, count, argv);
    cleanup(domain);
    ExitProcess(status);
}
