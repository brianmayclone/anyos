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
#ifdef CHAIN
__declspec(dllimport) unsigned bridge_value(void);
void mainCRTStartup(void) { ExitProcess(bridge_value() == 3002 ? 0 : 74); }
#else
__declspec(dllimport) unsigned probe_value(void);
void mainCRTStartup(void) { ExitProcess(probe_value() == 3002 ? 0 : 73); }
#endif
#endif
