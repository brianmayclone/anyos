// SPDX-License-Identifier: MIT
// The page behind CP_ACP, CP_OEMCP and CP_THREAD_ACP.
static u32 code_page(u32 cp) {
    if (cp != 0 && cp != 1 && cp != 3)
        return cp;
#ifdef _M_IX86
    return GetACP();
#else
    return 1252;
#endif
}
