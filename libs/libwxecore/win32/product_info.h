// SPDX-License-Identifier: MIT
// WXE exposes a Windows 10 workstation ABI but has no Microsoft product
// edition. The edition is unknown for every supported compatibility level.
#ifdef _M_IX86
int WIN(GetProductInfo, 20)
#else
EXPORT int
#endif
GetProductInfo(unsigned major, unsigned minor, unsigned sp_major, unsigned sp_minor,
               unsigned *product) {
    (void)minor;
    (void)sp_major;
    (void)sp_minor;
    if (!product || major < 6) {
        SetLastError(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    *product = 0; // PRODUCT_UNDEFINED
    return 1;
}
