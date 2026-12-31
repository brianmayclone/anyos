// SPDX-License-Identifier: MIT
// C++ templates give functions names of many hundred bytes. The library and
// the program that imports it have to load all the same. Exit 0 is success.
#ifdef LIBRARY
__declspec(dllexport) int __cdecl LONG(void) { return 77; }
int __stdcall start(void *a, int b, void *c) { return (void)a, (void)b, (void)c, 1; }
#else
__declspec(dllimport) int __cdecl LONG(void);
__declspec(dllimport) void __stdcall ExitProcess(unsigned);
void start(void) { ExitProcess(LONG() == 77 ? 0 : 1); }
#endif
