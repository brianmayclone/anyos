// One class shared by two UI threads, each with a native top-level surface.
API u32 GetWindowThreadProcessId(u32, u32 *);
API int GetClientRect(u32, int *);
API int SetWindowPos(u32, u32, int, int, int, int, u32);
API int DrawTextW(u32, const uint16_t *, int, int *, u32);
API int SetBkMode(u32, int);
API int MoveWindow(u32, int, int, int, int, int);

static struct {
    u32 atom, ready, proceed, root, child, main, worker_dc;
} ui_threads;

static int __stdcall surface_proc(u32 h, u32 msg, u32 w, u32 l) {
    if (msg == 0x417)
        return w + l;
    return DefWindowProcW(h, msg, w, l);
}

static u32 add_test_button(u32 h, int id) {
    return CreateWindowExW(0, (u32)L"BUTTON", L"Button", 0x50010000, 4, 4, 80, 25, h, id, loaded, 0);
}

static u32 __stdcall surface_worker(void *arg) {
    (void)arg;
    u32 h = CreateWindowExW(0, ui_threads.atom, L"Worker", 0x90000000, 10, 10, 240, 100, 0, 0, loaded, 0);
    if (!h)
        return 1;
    u32 first = add_test_button(h, 11), second = add_test_button(h, 12);
    if (!first || !second || SetFocus(first) || SetFocus(second) != first)
        return 2;
    u32 dc = GetDC(h);
    if (!dc || !Rectangle(dc, 0, 50, 40, 90))
        return 6;
    ui_threads.worker_dc = dc;
    ui_threads.root = h;
    ui_threads.child = first;
    if (!SetEvent(ui_threads.ready) || WaitForSingleObject(ui_threads.proceed, 5000))
        return 3;
    u32 msg[7];
    if (!PeekMessageW(msg, h, 0x417, 0x417, 1) || msg[0] != h || DispatchMessageW(msg) != 62 ||
        SetFocus(first) != second || !PostMessageW(ui_threads.main, 0x417, 21, 22))
        return 4;
    if (!Rectangle(dc, 40, 50, 90, 90) || !ReleaseDC(h, dc))
        return 7;
    return DestroyWindow(h) ? 0 : 5;
}

static int ui_draw_test(u32 dc) {
    int a[4] = {5, 6}, b[4] = {5, 6};
    const uint16_t word[4] = {'H', 'a', 'l', 'l'};
    int line = DrawTextW(dc, word, 4, a, 0x420);
    if (line <= 0 || a[3] != 6 + line || a[2] <= 5 || DrawTextW(dc, L"Hall", -1, b, 0x420) != line ||
        b[2] != a[2] || DrawTextW(dc, 0, 4, b, 0x420) || DrawTextW(dc, word, -2, b, 0x420))
        return 0;
    if (DrawTextW(dc, L"Hall Hall", -1, a, 0x410) != 2 * line || a[3] != 6 + 2 * line ||
        DrawTextW(dc, L"Hall\r\nHall", -1, b, 0x400) != 2 * line)
        return 0;
    int size[2], wide[2], literal[4] = {0};
    const uint16_t text[] = {'&', 'W', 'i', '!'};
    if (!GetTextExtentPoint32W(dc, word, 4, size) || size[0] != a[2] - 5 || size[1] != line ||
        !GetTextExtentPoint32W(dc, L"iii", 3, size) || !GetTextExtentPoint32W(dc, L"WWW", 3, wide) ||
        size[0] >= wide[0] || !GetTextExtentPoint32W(dc, text, 3, size) ||
        !DrawTextW(dc, L"&Wi", -1, literal, 0xc20) || size[0] != literal[2] || size[1] != literal[3])
        return 0;
    int box[4] = {-2, 35, 285, 105};
    return DrawTextW(dc, L"Grüße && Text", -1, box, 0x25) == (70 - line) / 2 + line &&
           SetBkMode(dc, 1) == 2 && DrawTextW(dc, L"Right", 5, box, 0x2a) == 70;
}

static int ui_threads_test(void) {
    u32 wc[12] = {48, 0, (u32)surface_proc, 0, 0, loaded, 0, 0, 0, 0, (u32)L"SurfaceProbe", 0};
    ui_threads.atom = RegisterClassExW(wc);
    ui_threads.ready = CreateEventExW(0, 0, 0, 0x1f0003);
    ui_threads.proceed = CreateEventExW(0, 0, 0, 0x1f0003);
    u32 tid, code;
    u32 thread = CreateThread(0, 0, surface_worker, 0, 0, &tid);
    if (!thread || WaitForSingleObject(ui_threads.ready, 5000))
        return 80;
    u32 root = ui_threads.root;
    if (GetWindowThreadProcessId(root, 0) != tid || DestroyWindow(root) ||
        UnregisterClassW((const uint16_t *)ui_threads.atom, loaded) || GetLastError() != 1412)
        return 81;
    u32 h = CreateWindowExW(0, wc[10], L"Main", 0x80010000, 0, 0, 290, 0, 0, 0, loaded, 0);
    if (!h || h == root || GetWindowThreadProcessId(h, 0) != GetCurrentThreadId())
        return 82;
    ui_threads.main = h;
    int rect[4];
    if (!GetClientRect(h, rect) || rect[2] != 290 || rect[3] ||
        !SetWindowPos(h, 0, 70, 130, 290, 120, 4) || !GetClientRect(h, rect) || rect[3] != 120 ||
        MoveWindow(h, 0, 0, 4097, 1, 0) || !GetClientRect(h, rect) || rect[3] != 120)
        return 83;
    u32 first = add_test_button(h, 11), second = add_test_button(h, 12);
    if (!first || !second || first == ui_threads.child || GetDlgItem(h, 11) != first ||
        SetFocus(first) || SetFocus(second) != first || !PostMessageW(root, 0x417, 30, 32))
        return 84;
    u32 dc = GetDC(h);
    if (!dc || ReleaseDC(root, ui_threads.worker_dc) || !Rectangle(dc, 0, 50, 50, 119) ||
        !ReleaseDC(h, dc) || !(dc = GetDC(h)) || !MoveWindow(h, 80, 110, 290, 110, 0) ||
        !Rectangle(dc, 30, 50, 80, 109) ||
        !ReleaseDC(h, dc) || !(dc = GetDC(h)))
        return 88;
    if (!ui_draw_test(dc))
        return 89;
    if (!SetEvent(ui_threads.proceed) || WaitForSingleObject(thread, 5000) ||
        !GetExitCodeThread(thread, &code) || code)
        return 85;
    u32 msg[7];
    if (!Rectangle(dc, 90, 50, 120, 109) || !ReleaseDC(h, dc) || GetWindowThreadProcessId(root, 0) ||
        GetWindowThreadProcessId(ui_threads.child, 0) ||
        !PeekMessageW(msg, h, 0x417, 0x417, 1) || msg[0] != h || DispatchMessageW(msg) != 43 ||
        SetFocus(first) != second || !DestroyWindow(h))
        return 86;
    h = CreateWindowExW(0, ui_threads.atom, L"Replacement", 0, 0, 0, 240, 100, 0, 0, loaded, 0);
    if (!h || !DestroyWindow(h) || !UnregisterClassW((const uint16_t *)ui_threads.atom, loaded) ||
        !CloseHandle(thread) || !CloseHandle(ui_threads.proceed) || !CloseHandle(ui_threads.ready))
        return 87;
    return 79;
}
