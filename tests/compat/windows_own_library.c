// SPDX-License-Identifier: MIT
// A program that brings libraries with the names of system libraries gets its
// own, both for an import and for LoadLibrary. Exit code 0, else the failed step.
// The same source builds the libraries, whose functions return numbers that the
// ones of the system never return.
#ifdef LIBRARY
__declspec(dllexport) int __stdcall AvRevertMmThreadCharacteristics(void *handle) {
    (void)handle;
    return 4711;
}
__declspec(dllexport) int __stdcall D3DCreateBlob(void *size, void *out) {
    (void)size, (void)out;
    return 4712;
}
int __stdcall DllMain(void *module, unsigned reason, void *reserved) {
    (void)module, (void)reason, (void)reserved;
    return 1;
}
#else
#define API __declspec(dllimport)
API int __stdcall AvRevertMmThreadCharacteristics(void *);
API void *__stdcall LoadLibraryA(const char *);
API void *__stdcall GetProcAddress(void *, const char *);
API void __stdcall ExitProcess(unsigned);
void __cdecl mainCRTStartup(void) {
    if (AvRevertMmThreadCharacteristics(0) != 4711) ExitProcess(1);
    void *compiler = LoadLibraryA("d3dcompiler_47.dll");
    if (!compiler) ExitProcess(2);
    int(__stdcall *blob)(void *, void *) = (int(__stdcall *)(void *, void *))GetProcAddress(compiler, "D3DCreateBlob");
    if (!blob) ExitProcess(3);
    ExitProcess(blob(0, 0) == 4712 ? 0 : 4);
}
#endif
