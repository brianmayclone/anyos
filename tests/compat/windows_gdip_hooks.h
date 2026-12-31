// SPDX-License-Identifier: MIT
// Both ABIs use pointer-sized startup and notification tokens.
static int test_gdip_hooks(void) {
#ifdef _WIN64
    uintptr_t dll = LoadLibraryA("gdiplus.dll");
#else
    uintptr_t dll = LoadLibraryExA("gdiplus.dll", 0, 0x800);
#endif
    int (__stdcall *start)(uintptr_t *, void *, void *) = GetProcAddress(dll, "GdiplusStartup");
    void (__stdcall *stop)(uintptr_t) = GetProcAddress(dll, "GdiplusShutdown");
    struct {
        unsigned version;
        uintptr_t callback;
        unsigned suppress, no_external, flags;
    } input;
    input.version = 2;
    input.callback = 0;
    input.suppress = input.no_external = 1;
    input.flags = 3;
    struct {
        int (__stdcall *hook)(uintptr_t *);
        void (__stdcall *unhook)(uintptr_t);
    } hooks;
    hooks.hook = NULL;
    hooks.unhook = NULL;
    uintptr_t startup, token, old = 0;
    if (!dll || !start || !stop || start(&startup, &input, NULL) != 2 ||
        start(&startup, &input, &hooks) || !startup || !hooks.hook || !hooks.unhook ||
        hooks.hook(NULL) != 2)
        return 0;
    int (__stdcall *attach)(uintptr_t *) = GetProcAddress(dll, "GdiplusNotificationHook");
    void (__stdcall *detach)(uintptr_t) = GetProcAddress(dll, "GdiplusNotificationUnhook");
    if (!attach || !detach || attach(NULL) != 2) return 0;
    for (unsigned i = 0; i < 65; ++i) {
        if ((i & 1 ? hooks.hook : attach)(&token) || !token || token == startup || token == old)
            return 0;
        (i & 1 ? detach : hooks.unhook)(token);
        old = token;
    }
    stop(startup);
    return hooks.hook(&token) == 18 && !token && attach(&token) == 18 && !token;
}
