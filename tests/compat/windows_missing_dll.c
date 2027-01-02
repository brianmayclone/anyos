// SPDX-License-Identifier: MIT
// Both executables call the same private DLL, directly or through bridge.dll.
// A zero-return import stub must never look like a successful run.
#ifdef LEAF
__declspec(dllexport) unsigned probe_value(void) { return 3002; }
#elif defined(BRIDGE)
__declspec(dllimport) unsigned probe_value(void);
__declspec(dllexport) unsigned bridge_value(void) { return probe_value(); }
#else
__declspec(dllimport) __declspec(noreturn) void __stdcall ExitProcess(unsigned);
#ifdef SYSTEM
// Windows libraries that anyOS does not have. system.exe only imports them,
// call.exe uses one. Nothing may end before the call itself.
__declspec(dllimport) int AuthzFreeContext(void *);
__declspec(dllimport) int DebugCreate(const void *, void **);
int (*volatile unused[2])();
void mainCRTStartup(void) {
    unused[0] = (int (*)())AuthzFreeContext;
    unused[1] = (int (*)())DebugCreate;
#ifdef CALL
    ExitProcess(AuthzFreeContext(0) ? 56 : 55); // FALSE, the program goes on
#else
    ExitProcess(0);
#endif
}
#elif defined(CHAIN)
__declspec(dllimport) unsigned bridge_value(void);
void mainCRTStartup(void) { ExitProcess(bridge_value() == 3002 ? 0 : 74); }
#else
__declspec(dllimport) unsigned probe_value(void);
void mainCRTStartup(void) { ExitProcess(probe_value() == 3002 ? 0 : 73); }
#endif
#endif
