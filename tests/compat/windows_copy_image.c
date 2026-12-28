// SPDX-License-Identifier: MIT
// CopyImage: bitmaps, icons and cursors, in the same and in another size.
// Exit code 0, or the line of the check that failed.
typedef unsigned U;
typedef __UINTPTR_TYPE__ P;
#define I __declspec(dllimport)
I P __stdcall CopyImage(P, U, int, int, U);
I P __stdcall CreateBitmap(int, int, U, U, const void *);
I int __stdcall DeleteObject(P);
I int __stdcall GetBitmapBits(P, int, void *);
I P __stdcall CreateIconIndirect(const void *);
I int __stdcall GetIconInfo(P, void *);
I int __stdcall DestroyIcon(P);
I int __stdcall DestroyCursor(P);
I U __stdcall GetLastError(void);
I void __stdcall SetLastError(U);
I __declspec(noreturn) void __stdcall ExitProcess(U);
#define CHECK(x) do { if (!(x)) ExitProcess(__LINE__); } while (0)

typedef struct { U icon, x, y; P mask, color; } Info;

void mainCRTStartup(void) {
    static const U four[4] = {0xff102030, 0xff405060, 0xff708090, 0xffa0b0c0};
    static const unsigned char none[4];
    U got[16];

    P bitmap = CreateBitmap(2, 2, 1, 32, four);
    P same = CopyImage(bitmap, 0, 0, 0, 0);
    CHECK(bitmap && same && same != bitmap);
    CHECK(GetBitmapBits(same, 16, got) == 16);
    for (U i = 0; i < 4; ++i) CHECK((got[i] & 0xffffff) == (four[i] & 0xffffff));
    // LR_COPYDELETEORG: the original is gone, the copy is twice as large.
    P large = CopyImage(bitmap, 0, 4, 4, 8);
    CHECK(large && !DeleteObject(bitmap));
    CHECK(GetBitmapBits(large, 64, got) == 64);
    for (U i = 0; i < 16; ++i) CHECK((got[i] & 0xffffff) == (four[i / 8 * 2 + i % 4 / 2] & 0xffffff));
    CHECK(DeleteObject(large));

    P mask = CreateBitmap(2, 2, 1, 1, none);
    Info info = {0, 1, 1, mask, same};
    P cursor = CreateIconIndirect(&info);
    P copy = CopyImage(cursor, 2, 0, 0, 0);
    CHECK(cursor && copy && copy != cursor && DestroyCursor(cursor));
    Info seen;
    CHECK(GetIconInfo(copy, &seen) && !seen.icon && seen.x == 1 && seen.y == 1);
    CHECK(DeleteObject(seen.mask) && DeleteObject(seen.color));
    // The hot spot grows with the cursor.
    P big = CopyImage(copy, 2, 8, 8, 0);
    CHECK(big && GetIconInfo(big, &seen) && seen.x == 4 && seen.y == 4);
    CHECK(DeleteObject(seen.mask) && DeleteObject(seen.color) && DestroyCursor(big));
    // LR_COPYRETURNORG with the same size returns the original.
    CHECK(CopyImage(copy, 2, 0, 0, 4) == copy);
    SetLastError(0);
    CHECK(!CopyImage(copy, 1, 0, 0, 0) && GetLastError() == 87); // not an icon
    CHECK(DestroyCursor(copy));

    info.icon = 1;
    P icon = CreateIconIndirect(&info);
    copy = CopyImage(icon, 1, 4, 4, 0);
    CHECK(icon && copy && GetIconInfo(copy, &seen) && seen.icon);
    CHECK(DeleteObject(seen.mask) && DeleteObject(seen.color) && DestroyIcon(icon) && DestroyIcon(copy));
    CHECK(DeleteObject(mask) && DeleteObject(same));

    SetLastError(0);
    CHECK(!CopyImage(0, 0, 0, 0, 0) && GetLastError());
    CHECK(!CopyImage(1, 7, 0, 0, 0) && GetLastError() == 87);
    ExitProcess(0);
}
