// SPDX-License-Identifier: MIT
// Loads the Vulkan driver of a card maker as the loader does, without a card
// (#3105). Exit 77: loaded, and it makes no instance without a card. 78: it made an
// instance. Any other code is the step that failed, 100 + n for a VkResult -n.
typedef unsigned U;
typedef void *P;
typedef void (__stdcall *Any)(void);
__declspec(dllimport) void __stdcall ExitProcess(U);
__declspec(dllimport) P __stdcall LoadLibraryA(const char *);
__declspec(dllimport) Any __stdcall GetProcAddress(P, const char *);
__declspec(dllimport) U __stdcall GetLastError(void);
__declspec(dllimport) P __stdcall GetStdHandle(U);
__declspec(dllimport) int __stdcall WriteFile(P, const void *, U, U *, P);
static void say(const char *text, U value) {
    char line[80];
    U n = 0, done;
    while (*text) line[n++] = *text++;
    for (int shift = 28; shift >= 0; shift -= 4) line[n++] = "0123456789abcdef"[value >> shift & 15];
    line[n++] = '\n';
    WriteFile(GetStdHandle((U)-11), line, n, &done, 0);
}
typedef Any (__stdcall *Get)(P, const char *);
typedef int (__stdcall *Negotiate)(U *);
typedef int (__stdcall *Count)(P, U *, P);
typedef int (__stdcall *Create)(const void *, const void *, P *);
void mainCRTStartup(void) {
    P module = LoadLibraryA("nvoglv64.dll");
    if (!module) say("load error ", GetLastError()), ExitProcess(1);
    say("loaded at ", (U)((unsigned long long)module >> 16));
    Negotiate negotiate = (Negotiate)GetProcAddress(module, "vk_icdNegotiateLoaderICDInterfaceVersion");
    Get get = (Get)GetProcAddress(module, "vk_icdGetInstanceProcAddr");
    if (!get) ExitProcess(2);
    U version = 5;
    int result = negotiate ? negotiate(&version) : 0;
    say("negotiated ", (U)result), say("interface ", version);
    if (result) ExitProcess(3);
    Create create = (Create)get(0, "vkCreateInstance");
    if (!create) ExitProcess(4);
    // VkApplicationInfo and VkInstanceCreateInfo
    static const struct { U type; P next; const char *name; U v; const char *engine; U e, api; } app = {0, 0, "probe", 1, "probe", 1, 1u << 22 | 1u << 12};
    static const struct { U type; P next; U flags; const void *app; U layers; P l; U extensions; P e; } info = {1, 0, 0, &app, 0, 0, 0, 0};
    P instance = 0;
    result = create(&info, 0, &instance);
    say("instance ", (U)result);
    // VK_ERROR_INCOMPATIBLE_DRIVER, or as NVIDIA 621.47 says it: VK_ERROR_INITIALIZATION_FAILED
    if (result) ExitProcess(result == -9 || result == -3 ? 77 : 100 - result);
    Count devices = (Count)get(instance, "vkEnumeratePhysicalDevices");
    U count = 0;
    if (devices) say("devices result ", (U)devices(instance, &count, 0)), say("devices ", count);
    ExitProcess(78);
}
