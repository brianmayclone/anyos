// SPDX-License-Identifier: MIT
// Native damage and an application-posted WM_PAINT are separate queue sources.
#include <stdint.h>
typedef uintptr_t H;
#define API __declspec(dllimport)
API __declspec(noreturn) void ExitProcess(unsigned);
API void Sleep(unsigned);
API unsigned short RegisterClassExA(const void *);
API H CreateWindowExA(unsigned, const char *, const char *, unsigned, int, int,
                      int, int, H, H, H, void *);
API int InvalidateRect(H, const int *, int);
API H CreateRectRgn(int, int, int, int);
API int GetWindowRgn(H, H);
API int SetWindowRgn(H, H, int);
API int GetUpdateRgn(H, H, int);
API int GetUpdateRect(H, int *, int);
API int PtInRegion(H, int, int);
API int GetRgnBox(H, int *);
API unsigned GetRegionData(H, unsigned, void *);
API int CombineRgn(H, H, H, int);
API int DeleteObject(H);
API H BeginPaint(H, void *);
API H GetDC(H);
API H GetWindowDC(H);
API int GetClipBox(H, int *);
API int RectVisible(H, const int *);
API int PtVisible(H, int, int);
API int ReleaseDC(H, H);
API unsigned SetTextColor(H, unsigned);
API unsigned GetTextColor(H);
API int GetTextFaceW(H, int, uint16_t *);
API int GetTextFaceA(H, int, char *);
API int GetCharWidth32W(H, unsigned, unsigned, int *);
API int GetCharWidth32A(H, unsigned, unsigned, int *);
API int GetTextExtentPoint32W(H, const uint16_t *, int, int *);
API unsigned GetFontData(H, unsigned, unsigned, void *, unsigned);
API unsigned GetOutlineTextMetricsW(H, unsigned, void *);
API unsigned GetOutlineTextMetricsA(H, unsigned, void *);
API int EndPaint(H, void *);
API int ValidateRect(H, const int *);
API int RedrawWindow(H, const int *, H, unsigned);
API int PeekMessageW(void *, H, unsigned, unsigned, unsigned);
API H GlobalAlloc(unsigned, H);
API H GlobalSize(H);
API H SetClipboardData(unsigned, H);
API H GetClipboardData(unsigned);
API int EmptyClipboard(void);
API int IsClipboardFormatAvailable(unsigned);
API unsigned GetClipboardSequenceNumber(void);
API H GetClipboardOwner(void);
API H GetOpenClipboardWindow(void);
API int OpenClipboard(H);
API int CloseClipboard(void);
API unsigned GetQueueStatus(unsigned);
API int GetCurrentInputMessageSource(unsigned *);
API int PostMessageW(H, unsigned, H, H);
API void PostQuitMessage(int);

API int SendNotifyMessageW(H, unsigned, H, H);
API int SendNotifyMessageA(H, unsigned, H, H);
API H CreateThread(void *, H, unsigned (*)(H), H, unsigned, unsigned *);
API unsigned WaitForSingleObject(H, unsigned);
API int CloseHandle(H);

API int GetCursorInfo(void *);
API int GetCursorPos(int *);
API int SetCursorPos(int, int);
API int ClipCursor(const int *);
API H GetCursor(void);
API int ShowCursor(int);
API H GetCapture(void);
API int GetCaretPos(int *);
API int SetCaretPos(int, int);
API int ShowCaret(H);
API int HideCaret(H);
API int DestroyCaret(void);
API int CreateCaret(H, H, int, int);
API H SetCapture(H);
API int ReleaseCapture(void);
static unsigned paints, notices, releases;
static unsigned sender(H h) {
    if (GetCapture() || SetCapture(h) || OpenClipboard(h) || CloseClipboard() || !SendNotifyMessageW(h, 0x8004, 3, 5))
        ExitProcess(21);
    return 0;
}
static H window_proc(H h, unsigned message, H w, H l) {
    (void)h;
    if (message == 0x8004 && w == 3 && l == 5) ++notices;
    if (message == 0x215 && !w && !l) ++releases;
    if (message == 15) ++paints;
    return message == 0x81;
}

static H message[6];
static int paint(H h, int remove) {
    return PeekMessageW(message, h, 15, 15, remove);
}

void mainCRTStartup(void) {
    static const char name[] = "Region";
    static const H cls[10] = {80, (H)window_proc, 0, 0, 0, 0, 0, 0, (H)name, 0};
    static const int left[] = {-4, 0, 60, 200}, right[] = {60, 0, 400, 200};
    static const int empty[] = {20, 10, 10, 50}, outside[] = {500, 60, 510, 100};
    if (!RegisterClassExA(cls))
        ExitProcess(1);
    H h = CreateWindowExA(0, name, name, 0x10000000, 0, 0, 320, 160, 0, 0, 0, 0);
    if (!h || ValidateRect((H)-2, 0) || ValidateRect(h, (const int *)1))
        ExitProcess(2);
    H outer = GetDC(0), inner = GetDC(0);
    if (!outer || !inner || outer == inner || SetTextColor(outer, 0x9876) ||
        GetTextColor(inner) || !ReleaseDC(0, inner) || ReleaseDC(0, inner) ||
        GetTextColor(outer) != 0x9876 || !ReleaseDC(0, outer))
        ExitProcess(25);
    outer = GetWindowDC(h);
    union { H words[40]; unsigned fields[80]; unsigned char bytes[320]; } otm;
    if (GetOutlineTextMetricsW(outer, 0, 0) != 290 ||
        GetOutlineTextMetricsW(outer, 320, &otm) != 290 || otm.fields[24] != 2048 ||
        otm.words[25] != 232 || otm.bytes[232] != 'S' || otm.bytes[233] ||
        GetOutlineTextMetricsA(outer, 320, &otm) != 261 || otm.fields[23] != 2048 ||
        otm.words[27] != 246 || otm.bytes[246] != 'R' || otm.bytes[247] != 'e')
        ExitProcess(31);
    unsigned char head[3] = {0, 0, 0xaa};
    if (GetFontData(outer, 0x64616568, 0, 0, 0) != 54 ||
        GetFontData(outer, 0x64616568, 18, head, 2) != 2 || head[0] != 8 || head[1] ||
        head[2] != 0xaa || GetFontData(outer, 0x64616568, 55, head, 1) != ~0u ||
        GetFontData(outer, 0x11223344, 0, 0, 0) != ~0u ||
        GetFontData(outer, 0, 0, head, 2) != 2 || head[0] || head[1] != 1)
        ExitProcess(32);
    int widths[4] = {0, 0, 0, -1}, extent[2];
    if (!GetCharWidth32W(outer, 'A', 'C', widths) || widths[0] <= 0 ||
        !GetTextExtentPoint32W(outer, L"B", 1, extent) || widths[1] != extent[0] ||
        widths[2] <= 0 || widths[3] != -1 || GetCharWidth32W(outer, 9, 8, widths) ||
        !GetCharWidth32A(outer, 64, 66, widths) || widths[0] <= 0 || widths[3] != -1)
        ExitProcess(33);
    uint16_t face[8];
    char small[4] = {0, 0, 1, 2};
    if (GetTextFaceW(outer, 0, 0) != 7 || GetTextFaceW(outer, 8, face) != 7 ||
        face[0] != 'S' || face[5] != 'o' || face[6] || GetTextFaceA(outer, 3, small) != 2 ||
        small[0] != 'S' || small[1] != 'F' || small[2] || small[3] != 2)
        ExitProcess(29);
    inner = GetWindowDC(h);
    int clip[4];
    if (!outer || !inner || outer == inner || SetTextColor(outer, 0x112233) ||
        GetTextColor(inner) || GetClipBox(inner, clip) != 2 || clip[2] != 320 || clip[3] != 160 ||
        !RectVisible(inner, left) || RectVisible(inner, outside) || RectVisible(inner, empty) ||
        !PtVisible(inner, 319, 159) || PtVisible(inner, 320, 159) || PtVisible(0, 0, 0) != -1 ||
        ReleaseDC(0, inner) || !ReleaseDC(h, inner) || !ReleaseDC(h, outer))
        ExitProcess(26);
    Sleep(200);
    for (unsigned i = 0; i < 32; ++i)
        PeekMessageW(message, 0, 0, 0, 1);
    struct { unsigned size, flags; H cursor; int x, y; } ci = {0};
    int pos[2];
    if (GetCursorInfo(&ci)) ExitProcess(27);
    ci.size = sizeof(ci);
    if (GetCursorPos(pos) && (!GetCursorInfo(&ci) || ci.flags != 1 || ci.cursor != GetCursor() ||
        ci.x != pos[0] || ci.y != pos[1] || ShowCursor(0) != -1 || !GetCursorInfo(&ci) ||
        ci.flags || ci.cursor != GetCursor() || ShowCursor(1) != 0))
        ExitProcess(28);
    if (!InvalidateRect(h, empty, 0) || !InvalidateRect(h, outside, 0) || paint(h, 1))
        ExitProcess(3);
    if (!InvalidateRect(h, 0, 0) || !ValidateRect(h, left) || !ValidateRect(h, right) || paint(h, 1))
        ExitProcess(4);
    if (!InvalidateRect(h, left, 0) || !InvalidateRect(h, right, 0) || !ValidateRect(h, left) ||
        !paint(h, 0) || !ValidateRect(h, outside) || !paint(h, 0) || !ValidateRect(h, right) ||
        paint(h, 1))
        ExitProcess(5);
    if (!InvalidateRect(h, 0, 0) || !paint(h, 1) || paint(h, 1))
        ExitProcess(6);
    if (!InvalidateRect(h, 0, 0) || !paint(h, 0) || !PostMessageW(h, 15, 123, 456) ||
        !ValidateRect(h, 0) || !paint(h, 1) || message[2] != 123 || message[3] != 456 || paint(h, 1))
        ExitProcess(7);
    H region = CreateRectRgn(1, 2, 3, 4), ps[10];
    static const int hole[] = {20, 10, 30, 40};
    int box[4];
    if (!region || GetUpdateRgn(h, 0, 0) || GetUpdateRgn((H)-2, region, 0) ||
        GetUpdateRgn(h, region, 0) != 1 || GetUpdateRect(h, box, 0))
        ExitProcess(8);
    if (!InvalidateRect(h, left, 0) || GetUpdateRgn(h, region, 0) != 2 ||
        !GetUpdateRect(h, box, 0) || box[0] || box[1] || box[2] != 60 ||
        !ValidateRect(h, hole) || !paint(h, 1) || paint(h, 1))
        ExitProcess(9);
    if (GetUpdateRgn(h, region, 0) != 3 || GetRgnBox(region, box) != 3 ||
        !PtInRegion(region, 3, 5) || PtInRegion(region, 25, 16) ||
        PtInRegion(region, 60, 2) || !PtInRegion(region, 35, 18))
        ExitProcess(10);
    unsigned data[64] = {99}, bytes = GetRegionData(region, 0, 0);
    if (bytes < 64 || bytes > sizeof(data) || GetRegionData(region, bytes - 1, data) ||
        data[0] != 99 || GetRegionData(region, bytes, data) != bytes || data[0] != 32 ||
        data[1] != 1 || data[2] * 16 != bytes - 32 || data[3] != bytes - 32) ExitProcess(77);
    H copy = CreateRectRgn(0, 0, 0, 0);
    if (!copy || CombineRgn(copy, region, 0, 5) != 3 || !PtInRegion(copy, 3, 5) ||
        PtInRegion(copy, 25, 16) || CombineRgn(copy, copy, region, 3) != 1 ||
        !DeleteObject(copy)) ExitProcess(76);
    if (!RedrawWindow(h, 0, region, 8) || GetUpdateRect(h, box, 0) ||
        !RedrawWindow(h, 0, region, 1) || GetUpdateRgn(h, region, 0) != 3 ||
        PtInRegion(region, 25, 16) || !PtInRegion(region, 3, 5))
        ExitProcess(12);
    unsigned previous = paints;
    if (!RedrawWindow(h, 0, 0, 256) || paints != previous + 1 || paint(h, 1))
        ExitProcess(13);
    if (!BeginPaint(h, ps) || GetUpdateRgn(h, region, 0) != 1 ||
        GetUpdateRect(h, box, 0) || !EndPaint(h, ps) || !DeleteObject(region))
        ExitProcess(11);
    if (!RedrawWindow(h, 0, 0, 2) || !paint(h, 0) || GetUpdateRect(h, box, 0) ||
        !RedrawWindow(h, 0, 0, 16) || paint(h, 1) || !RedrawWindow(h, 0, 0, 256) ||
        paints != previous + 1)
        ExitProcess(14);
    if (GetClipboardOwner() || CloseClipboard() || OpenClipboard((H)-1) ||
        !OpenClipboard(h) || GetOpenClipboardWindow() != h || OpenClipboard(0) ||
        GetClipboardOwner() || !CloseClipboard() || GetOpenClipboardWindow() ||
        !OpenClipboard(0) || !CloseClipboard())
        ExitProcess(19);
    H text = GlobalAlloc(0x42, 16);
    unsigned sequence = GetClipboardSequenceNumber();
    if (!text || EmptyClipboard() || !OpenClipboard(h) || !EmptyClipboard() ||
        GetClipboardOwner() != h || IsClipboardFormatAvailable(13) ||
        SetClipboardData(13, text) != text || !CloseClipboard() ||
        GetClipboardSequenceNumber() == sequence || !IsClipboardFormatAvailable(13) ||
        IsClipboardFormatAvailable(2) || GetClipboardData(13) ||
        !OpenClipboard(0) || GetClipboardData(13) != text || !EmptyClipboard() ||
        GetClipboardOwner() || IsClipboardFormatAvailable(13) ||
        GlobalSize(text) || !CloseClipboard()) ExitProcess(61);
    if (!PostMessageW(h, 0x8001, 5, 6) || GetQueueStatus(8) != 0x80008 ||
        GetQueueStatus(8) != 0x80000 || GetQueueStatus(0x100) != 0x1000100 ||
        !PeekMessageW(message, h, 0x8001, 0x8001, 1) || message[2] != 5 || message[3] != 6)
        ExitProcess(15);
    if (!PostMessageW(h, 0x8002, 0, 0) || !PeekMessageW(message, h, 0x8002, 0x8002, 0) ||
        GetQueueStatus(0x108) != 0x1080100 || !PeekMessageW(message, h, 0x8002, 0x8002, 1))
        ExitProcess(17);
    if (!InvalidateRect(h, left, 0) || GetQueueStatus(32) != 0x200020 ||
        GetQueueStatus(32) != 0x200000 || !paint(h, 1) || !ValidateRect(h, 0))
        ExitProcess(16);
    unsigned source[3] = {5, 6, 7};
    if (!PostMessageW(h, 0x100, 65, 0) || !PeekMessageW(message, h, 0x100, 0x100, 1) ||
        GetCurrentInputMessageSource(0) || !GetCurrentInputMessageSource(source) ||
        source[0] || source[1] || source[2] != 7)
        ExitProcess(18);
    if (SendNotifyMessageW(h, 0x0c, 0, (H)name) || SendNotifyMessageW(0, 0x8004, 3, 5) ||
        !SendNotifyMessageA(h, 0x8004, 3, 5) || notices != 1 || !OpenClipboard(h))
        ExitProcess(20);
    if (GetCapture() || SetCapture(h) || GetCapture() != h || SetCapture(h) != h || releases)
        ExitProcess(23);
    int bounds[4] = {20, 30, 120, 130};
    if (GetCursorPos(pos)) {
        if (!ClipCursor(bounds) || !SetCursorPos(74, 81) || !GetCursorPos(pos) ||
            pos[0] != 74 || pos[1] != 81 || !SetCursorPos(18, 199) ||
            !GetCursorPos(pos) || pos[0] != 20 || pos[1] != 129 || !ClipCursor(0))
            ExitProcess(42);
    }
    H worker = CreateThread(0, 0, sender, h, 0, 0);
    if (!worker || WaitForSingleObject(worker, 5000) || !CloseHandle(worker) ||
        !CloseClipboard() || notices != 1 || PeekMessageW(message, h, 0x8004, 0x8004, 1) ||
        notices != 2)
        ExitProcess(22);
    if (GetCapture() != h || !ReleaseCapture() || GetCapture() || releases != 1)
        ExitProcess(24);
    if (GetCaretPos(pos) || SetCaretPos(1, 1) || CreateCaret((H)-1, 0, 1, 1) ||
        !CreateCaret(h, 0, 2, 14) || !SetCaretPos(8, 24) || !GetCaretPos(pos) ||
        pos[0] != 8 || pos[1] != 24 || ShowCaret((H)-2) || !HideCaret(0) ||
        !ShowCaret(h) || !ShowCaret(h) || !SetCaretPos(-1, 3) || !HideCaret(h) ||
        !CreateCaret(h, 1, 0, 0) || !GetCaretPos(pos) || pos[0] || pos[1] ||
        !ShowCaret(0) || !DestroyCaret() || DestroyCaret() || GetCaretPos(pos))
        ExitProcess(30);
    // Only undecorated popups have a fully client-owned clipping area.
    h = CreateWindowExA(0, name, name, 0x90000000, 0, 0, 80, 48, 0, 0, 0, 0);
    region = CreateRectRgn(1, 2, 3, 4);
    if (!h || !region || GetWindowRgn(h, region) || !PtInRegion(region, 1, 2) ||
        !SetWindowRgn(h, CreateRectRgn(-3, 1, 20, 10), 0) || GetWindowRgn(h, region) != 2 ||
        GetRgnBox(region, box) != 2 || box[0] != -3 || box[3] != 10 ||
        !SetWindowRgn(h, CreateRectRgn(0, 0, 0, 0), 0) || GetWindowRgn(h, region) != 1 ||
        !SetWindowRgn(h, 0, 0) || GetWindowRgn(h, region) || !DeleteObject(region))
        ExitProcess(35);
    PostQuitMessage(0);
    ExitProcess(0);
}
