// SPDX-License-Identifier: MIT
// A program that brings its own d3dcompiler_47.dll gets that one, both for an
// import and for LoadLibrary. Its own avrt.dll is a name that WXE provides itself:
// it must start all the same. Exit code 0, else the failed step.
// The same source builds the libraries. Their functions return numbers that the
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
API int __stdcall D3DCreateBlob(void *, void *);
API void *__stdcall LoadLibraryA(const char *);
API void *__stdcall GetProcAddress(void *, const char *);
API void __stdcall ExitProcess(unsigned);
void __cdecl mainCRTStartup(void) {
    int avrt = AvRevertMmThreadCharacteristics(0);
    if (avrt && avrt != 4711) ExitProcess(1);
    if (D3DCreateBlob(0, 0) != 4712) ExitProcess(5);
    void *compiler = LoadLibraryA("d3dcompiler_47.dll");
    if (!compiler) ExitProcess(2);
    int(__stdcall *blob)(void *, void *) = (int(__stdcall *)(void *, void *))GetProcAddress(compiler, "D3DCreateBlob");
    if (!blob) ExitProcess(3);
    ExitProcess(blob(0, 0) == 4712 ? 0 : 4);
}
#endif
