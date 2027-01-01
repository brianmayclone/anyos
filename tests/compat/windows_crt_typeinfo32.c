// SPDX-License-Identifier: MIT
// Place type3040.dll next to the executable. Verify the detach callback
// completed before exercising the other built-in VCRUNTIME140 imports.
#include <stdint.h>
#define IMPORT __declspec(dllimport)
IMPORT void __std_type_info_destroy_list(void *);
static __declspec(align(8)) uintptr_t list[2];

#ifdef PLUGIN
static volatile int *result;

void __stdcall Report(volatile int *out) {
    result = out;
}

int __stdcall DllMain(void *module, unsigned reason, void *reserved) {
    (void)module;
    if (reason == 0 && !reserved && result) {
        __std_type_info_destroy_list(list);
        *result = 1;
    }
    return 1;
}
#else
#define API IMPORT __stdcall
API void *LoadLibraryA(const char *);
API void *GetProcAddress(void *, const char *);
API int FreeLibrary(void *);
API __declspec(noreturn) void ExitProcess(unsigned);
IMPORT const char *__std_type_info_name(void *, void *);
IMPORT uint32_t __std_type_info_hash(const void *);
IMPORT int __std_type_info_compare(const void *, const void *);
struct ExceptionData {
    const char *what;
    unsigned char owns;
};
IMPORT void __std_exception_copy(const struct ExceptionData *, struct ExceptionData *);
IMPORT void __std_exception_destroy(struct ExceptionData *);

static int equal(const char *a, const char *b) {
    if (!a) return 0;
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return *a == *b;
}

void mainCRTStartup(void) {
    void *module = LoadLibraryA("type3040.dll");
    if (!module) ExitProcess(10);
    void (__stdcall *report)(volatile int *) = GetProcAddress(module, "Report");
    if (!report) ExitProcess(11);
    volatile int detached = 0;
    report(&detached);
    if (!FreeLibrary(module) || detached != 1) ExitProcess(12);

    static struct {
        const char *cached;
        char raw[24];
    } a = {0, ".?AVWidget@ui@@"}, b = {0, ".?AVWidget@ui@@"}, number = {0, ".H"};
    const char *name = __std_type_info_name(&a, list);
    if (!equal(name, "class ui::Widget") || !list[0] || a.cached != name ||
        __std_type_info_name(&a, list) != name) ExitProcess(20);
    if (__std_type_info_compare(&a, &b) || !__std_type_info_compare(&a, &number))
        ExitProcess(21);
    // FNV-1a, 32 bits, on "?AVWidget@ui@@" without the leading marker.
    if (__std_type_info_hash(&a) != 0xc63d3da1u ||
        __std_type_info_hash(&b) != 0xc63d3da1u) ExitProcess(22);
    __std_type_info_destroy_list(list);
    if (list[0]) ExitProcess(23);

    struct ExceptionData borrowed = {"literal", 0}, copy = {0, 0};
    __std_exception_copy(&borrowed, &copy);
    if (copy.what != borrowed.what || copy.owns) ExitProcess(30);
    __std_exception_destroy(&copy);
    if (copy.what || copy.owns) ExitProcess(31);
    char text[] = "owned";
    struct ExceptionData source = {text, 1};
    __std_exception_copy(&source, &copy);
    text[0] = 'x';
    if (!copy.owns || copy.what == text || !equal(copy.what, "owned")) ExitProcess(32);
    __std_exception_destroy(&copy);
    if (copy.what || copy.owns) ExitProcess(33);
    ExitProcess(0);
}
#endif
