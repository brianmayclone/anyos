// SPDX-License-Identifier: MIT
// This dependency is loaded only through a dynamic import, after startup.
#ifdef REFUSED_IMPORT
__declspec(dllimport) int dll_ready(void);
int attach(void *module, unsigned reason, void *reserved) {
    // Must never run if the dependency refused process attachment.
    return reason != 1 || dll_ready();
}
#else
static unsigned attached;
__declspec(dllexport) unsigned dependency_ready(void) { return attached; }
int attach(void *module, unsigned reason, void *reserved) {
    if (reason == 1) {
        if (attached || !module || reserved)
            return 0;
        attached = 1;
    }
    return 1;
}
#endif
