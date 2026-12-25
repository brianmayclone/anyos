// SPDX-License-Identifier: MIT
// Enhanced metafiles: recording, the bytes of the file, playback and records.
#include <windows.h>
#include <stdio.h>

static int failures, checks;
static void check(int ok, const char *what) {
    ++checks;
    if (ok) return;
    ++failures;
    printf("FAIL %s (error %lu)\n", what, GetLastError());
}
typedef struct { int records, types[128], stop_at; HDC dc; } Seen;
static int CALLBACK visit(HDC dc, HANDLETABLE *table, const ENHMETARECORD *r, int count, LPARAM data) {
    Seen *s = (Seen *)data;
    (void)count;
    if (r->iType < 128) ++s->types[r->iType];
    if (++s->records == s->stop_at) return 0;
    if (dc) PlayEnhMetaFileRecord(dc, table, r, (UINT)count);
    return 7;
}
static COLORREF at(HDC dc, int x, int y) { return GetPixel(dc, x, y); }

int main(void) {
    HDC screen = CreateDCW(L"DISPLAY", 0, 0, 0), memory = CreateCompatibleDC(screen);
    BITMAPINFO info = {{sizeof(BITMAPINFOHEADER), 200, -200, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}};
    void *pixels = 0;
    HBITMAP bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &pixels, 0, 0);
    HGDIOBJ before = SelectObject(memory, bitmap);
    RECT all = {0, 0, 200, 200};
    int w = GetDeviceCaps(screen, HORZRES), mm = GetDeviceCaps(screen, HORZSIZE), h = GetDeviceCaps(screen, VERTRES), mmh = GetDeviceCaps(screen, VERTSIZE);
    // 100 by 100 pixels of the reference device
    RECT frame = {0, 0, 100 * mm * 100 / w, 100 * mmh * 100 / h};
    WCHAR path[MAX_PATH], title[] = L"wxe\0test\0";
    GetTempPathW(MAX_PATH, path);
    lstrcatW(path, L"wxe-test.emf");

    HDC dc = CreateEnhMetaFileW(screen, path, &frame, title);
    check(dc != 0, "CreateEnhMetaFile");
    check(GetObjectType(dc) == OBJ_ENHMETADC, "type of the context");
    RECT box;
    check(GetClipBox(dc, &box) != ERROR && box.right >= 100 && box.bottom >= 100, "clip box");
    HBRUSH red = CreateSolidBrush(RGB(255, 0, 0)), hatch = CreateHatchBrush(HS_CROSS, RGB(0, 0, 255));
    HPEN pen = CreatePen(PS_SOLID, 1, RGB(0, 128, 0));
    check(SelectObject(dc, red) == GetStockObject(WHITE_BRUSH), "previous brush");
    SelectObject(dc, GetStockObject(NULL_PEN));
    Rectangle(dc, 0, 0, 51, 51);
    int level = SaveDC(dc);
    SelectObject(dc, pen);
    SelectObject(dc, hatch);
    IntersectClipRect(dc, 50, 0, 100, 40);
    MoveToEx(dc, 50, 10, 0);
    LineTo(dc, 100, 10);
    RestoreDC(dc, level);
    check(GetCurrentObject(dc, OBJ_BRUSH) == red, "brush after RestoreDC");
    RECT part = {60, 60, 80, 80};
    FillRect(dc, &part, GetStockObject(BLACK_BRUSH));
    POINT three[3] = {{0, 100}, {40, 100}, {0, 60}};
    Polygon(dc, three, 3);
    SetTextColor(dc, RGB(1, 2, 3));
    check(TextOutW(dc, 5, 80, L"Text", 4), "TextOut");
    RECT words = {0, 0, 60, 100};
    check(DrawTextW(dc, L"one two three four", -1, &words, DT_WORDBREAK) > 16, "DrawText in lines");
    UINT blue = 0xff0000ff;
    BITMAPINFO dot = {{sizeof(BITMAPINFOHEADER), 1, 1, 1, 32, BI_RGB, 0, 0, 0, 0, 0}, {{0}}};
    check(StretchDIBits(dc, 90, 90, 10, 10, 0, 0, 1, 1, &blue, &dot, DIB_RGB_COLORS, SRCCOPY) == 1, "StretchDIBits");
    check(BitBlt(dc, 80, 0, 10, 10, memory, 0, 0, SRCCOPY), "BitBlt");
    check(GdiComment(dc, 5, (const BYTE *)"hello"), "GdiComment");
    check(!CloseEnhMetaFile(memory), "closing another context");
    HENHMETAFILE file = CloseEnhMetaFile(dc);
    check(file != 0, "CloseEnhMetaFile");
    check(GetObjectType(file) == OBJ_ENHMETAFILE, "type of the file");
    check(!GetObjectType(dc), "the context is gone");
    DeleteObject(red), DeleteObject(hatch), DeleteObject(pen);

    ENHMETAHEADER head = {0};
    check(GetEnhMetaFileHeader(file, sizeof head, &head) == sizeof head && head.iType == EMR_HEADER && head.dSignature == ENHMETA_SIGNATURE, "header");
    UINT size = GetEnhMetaFileBits(file, 0, 0);
    check(size == head.nBytes && head.rclFrame.right == frame.right && head.rclBounds.left == 0 && head.rclBounds.bottom >= 98 && head.rclBounds.bottom <= 100, "bounds, frame and size");
    printf("bytes %u records %lu handles %u bounds %ld %ld %ld %ld\n", size, head.nRecords, head.nHandles, head.rclBounds.left, head.rclBounds.top, head.rclBounds.right, head.rclBounds.bottom);
    WCHAR text[32];
    check(GetEnhMetaFileDescriptionW(file, 32, text) == 10 && !lstrcmpW(text, L"wxe") && !lstrcmpW(text + 4, L"test"), "description");

    Seen seen = {0};
    check(EnumEnhMetaFile(0, file, visit, &seen, 0) == 7, "EnumEnhMetaFile");
    check(seen.records == (int)head.nRecords && seen.types[EMR_EOF] == 1 && seen.types[EMR_GDICOMMENT] == 1, "all records");
    check(seen.types[EMR_CREATEBRUSHINDIRECT] == 2 && seen.types[EMR_CREATEPEN] == 1, "objects");
    check(seen.types[EMR_DELETEOBJECT] == 0, "objects outlive the file");
    check(seen.types[EMR_SAVEDC] == 1 && seen.types[EMR_RESTOREDC] == 1, "saved states");
    check(seen.types[EMR_EXTTEXTOUTW] >= 3, "text records");
    seen = (Seen){.stop_at = 2};
    check(EnumEnhMetaFile(0, file, visit, &seen, 0) == 0 && seen.records == 2, "stopping");

    // Twice as large: 100 pixels become 200.
    HENHMETAFILE files[3] = {file, GetEnhMetaFileW(path), 0};
    BYTE *bits = malloc(size);
    check(bits && GetEnhMetaFileBits(file, size, bits) == size && (files[2] = SetEnhMetaFileBits(size, bits)) != 0, "file from its bytes");
    check(files[1] != 0, "file from the disk");
    for (int i = 0; i < 4; ++i) {
        FillRect(memory, &all, GetStockObject(WHITE_BRUSH));
        if (i < 3) check(PlayEnhMetaFile(memory, files[i], &all), "PlayEnhMetaFile");
        else check(EnumEnhMetaFile(memory, file, visit, &(Seen){0}, &all) == 7, "EnumEnhMetaFile with playback");
        check(at(memory, 90, 90) == RGB(255, 0, 0), "rectangle");
        check(at(memory, 150, 20) == RGB(0, 128, 0), "line in the clip");
        check(at(memory, 140, 140) == RGB(0, 0, 0) && at(memory, 162, 162) == RGB(255, 255, 255), "filled rectangle");
        check(at(memory, 10, 190) == RGB(255, 0, 0) && at(memory, 100, 130) == RGB(255, 255, 255), "polygon");
        check(at(memory, 190, 190) == RGB(0, 0, 255), "picture");
        check(GetTextColor(memory) == 0 && GetCurrentObject(memory, OBJ_BRUSH) == GetStockObject(WHITE_BRUSH), "state of the target");
        for (int k = 0; i < 3 && k < 6 && i == 0; ++k) printf("%06lx%c", at(memory, 30 * k + 20, 90), k < 5 ? ' ' : '\n');
    }
    // A damaged file is refused.
    for (UINT i = 0; bits && i < size; i += 4) {
        DWORD keep = *(DWORD *)(bits + i);
        *(DWORD *)(bits + i) = 0xfffffff0u;
        HENHMETAFILE bad = SetEnhMetaFileBits(size, bits);
        if (bad) PlayEnhMetaFile(memory, bad, &all), DeleteEnhMetaFile(bad);
        *(DWORD *)(bits + i) = keep;
    }
    check(!SetEnhMetaFileBits(size - 4, bits), "a file without its end");
    HENHMETAFILE copy = CopyEnhMetaFileW(file, 0);
    check(copy && GetEnhMetaFileBits(copy, 0, 0) == size, "CopyEnhMetaFile");
    check(DeleteEnhMetaFile(copy) && !DeleteEnhMetaFile(copy), "DeleteEnhMetaFile");
    for (int i = 0; i < 3; ++i) check(DeleteEnhMetaFile(files[i]), "deleting the files");
    DeleteFileW(path);
    free(bits);
    SelectObject(memory, before);
    DeleteObject(bitmap);
    DeleteDC(memory);
    DeleteDC(screen);
    printf("metafile: %d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
