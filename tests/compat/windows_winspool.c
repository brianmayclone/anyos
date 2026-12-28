// SPDX-License-Identifier: MIT
// WINSPOOL.DRV without printers. Works with and without a printer on Windows
// as far as the calls name no real one.
typedef unsigned long long u64;
typedef unsigned u32;
typedef unsigned short u16;
typedef unsigned char u8;
#define IMPORT __declspec(dllimport)
IMPORT void ExitProcess(u32);
IMPORT u32 GetLastError(void);
IMPORT void SetLastError(u32);
IMPORT void *LoadLibraryW(const u16 *);
IMPORT void *GetProcAddress(void *, const char *);
IMPORT int OpenPrinterW(const u16 *, u64 *, const void *);
IMPORT int ClosePrinter(u64);
IMPORT int GetPrinterW(u64, u32, void *, u32, u32 *);
IMPORT int EnumPrintersW(u32, const u16 *, u32, void *, u32, u32 *, u32 *);
IMPORT int DeviceCapabilitiesW(const u16 *, const u16 *, u16, void *, const void *);
IMPORT int DocumentPropertiesW(u64, u64, const u16 *, void *, const void *, u32);
IMPORT int IsValidDevmodeW(const void *, u64);
IMPORT u32 StartDocPrinterW(u64, u32, const void *);
IMPORT int XcvDataW(u64, const u16 *, const void *, u32, void *, u32, u32 *, u32 *);
IMPORT u64 AddPrinterW(const u16 *, u32, const void *);
IMPORT int DeletePrinter(u64);
IMPORT int DeletePrinterDriverExW(const u16 *, const u16 *, const u16 *, u32, u32);
#define CHECK(code, ok) do { if (!(ok)) ExitProcess(code); } while (0)

void mainCRTStartup(void) {
    static const u16 missing[] = L"WXE no such printer";
    void *library = LoadLibraryW(L"winspool.drv");
    CHECK(1, library);
    int (*by_ordinal)(u16 *, u32 *) = (int (*)(u16 *, u32 *))GetProcAddress(library, (const char *)203);
    CHECK(2, by_ordinal);
    CHECK(3, (void *)by_ordinal == GetProcAddress(library, "GetDefaultPrinterW"));
    CHECK(4, GetProcAddress(library, (const char *)201) == GetProcAddress(library, "GetDefaultPrinterA"));
    // A missing default printer and a short buffer are both failures.
    u32 size = 0;
    SetLastError(0);
    CHECK(5, !by_ordinal(0, &size) && (GetLastError() == 2 || GetLastError() == 122));
    u64 printer = 99;
    CHECK(6, !OpenPrinterW(missing, &printer, 0) && GetLastError() == 1801 && !printer);
    CHECK(7, !ClosePrinter(0) && GetLastError() == 6);
    CHECK(8, !GetPrinterW(0, 2, 0, 0, &size) && GetLastError() == 6);
    u32 needed = 5, count = 5;
    CHECK(9, EnumPrintersW(2, 0, 4, 0, 0, &needed, &count) || GetLastError() == 122);
    CHECK(10, needed || !count);
    CHECK(11, DeviceCapabilitiesW(missing, 0, 2, 0, 0) == -1);
    CHECK(12, DocumentPropertiesW(0, 0, missing, 0, 0, 0) < 0);
    CHECK(13, !StartDocPrinterW(0, 1, 0) && GetLastError() == 6);
    static u16 mode[110];
    mode[34] = 220;
    CHECK(14, IsValidDevmodeW(mode, sizeof mode));
    mode[35] = 8; // private data beyond the buffer
    CHECK(15, !IsValidDevmodeW(mode, sizeof mode));
    CHECK(16, !IsValidDevmodeW(0, 220));
    u32 status = 0;
    CHECK(17, !XcvDataW(0, L"MonitorUI", 0, 0, 0, 0, &needed, &status) && GetLastError() == 6);
    CHECK(18, !AddPrinterW(0, 2, 0) && GetLastError());
    CHECK(19, !DeletePrinter(0) && GetLastError() == 6);
    CHECK(20, !DeletePrinterDriverExW(0, 0, missing, 0, 0) && GetLastError() == 1797);
    ExitProcess(0);
}
