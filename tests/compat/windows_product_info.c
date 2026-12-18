// SPDX-License-Identifier: MIT
#define API __declspec(dllimport) __stdcall
typedef unsigned U;
typedef int (__stdcall *Product)(U, U, U, U, U *);
API void *LoadLibraryA(const char *);
API Product GetProcAddress(void *, const char *);
API int GetProductInfo(U, U, U, U, U *);
API U GetLastError(void);
API __declspec(noreturn) void ExitProcess(U);

void mainCRTStartup(void) {
    U product = 123;
    if (GetProductInfo(5, 1, 0, 0, &product) || GetLastError() != 87)
        ExitProcess(1);
    if (GetProductInfo(10, 0, 0, 0, 0) || GetLastError() != 87)
        ExitProcess(2);
    if (!GetProductInfo(6, 0, 0, 0, &product) || product)
        ExitProcess(3);
    const char *names[] = {"kernel32.dll", "kernelbase.dll"};
    for (U i = 0; i < 2; ++i) {
        void *module = LoadLibraryA(names[i]);
        Product get = module ? GetProcAddress(module, "GetProductInfo") : 0;
        product = 123;
        if (!get || !get(10, 0, 0, 0, &product) || product)
            ExitProcess(4 + i);
    }
    ExitProcess(0);
}
