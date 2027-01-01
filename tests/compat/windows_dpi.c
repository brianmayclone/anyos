// SPDX-License-Identifier: MIT
// PE32+ test for both DPI virtualization and system-aware device pixels.
typedef unsigned int UINT;
typedef unsigned long long Handle;
#define IMPORT __declspec(dllimport)

IMPORT Handle GetStdHandle(UINT);
IMPORT int WriteFile(Handle, const void *, UINT, UINT *, void *);
IMPORT __declspec(noreturn) void ExitProcess(UINT);
IMPORT void Sleep(UINT);
IMPORT Handle LoadLibraryA(const char *);
IMPORT void *GetProcAddress(Handle, const char *);
IMPORT Handle OpenProcess(UINT, int, UINT);
IMPORT UINT GetCurrentProcessId(void);
IMPORT int CloseHandle(Handle);
IMPORT UINT GetProcessDpiAwareness(Handle, int *);
IMPORT int GetSystemMetrics(int);
IMPORT int GetSystemMetricsForDpi(int, UINT);
IMPORT UINT GetDpiForSystem(void);
IMPORT UINT GetDpiForWindow(Handle);
IMPORT int SetProcessDPIAware(void);
IMPORT int SetProcessDpiAwarenessContext(Handle);
IMPORT int IsProcessDPIAware(void);
IMPORT Handle CreateThread(void *, Handle, UINT (*)(void *), void *, UINT, UINT *);
IMPORT UINT WaitForSingleObject(Handle, UINT);
IMPORT int GetExitCodeThread(Handle, UINT *);
IMPORT Handle SetThreadDpiAwarenessContext(Handle);
IMPORT int IsValidDpiAwarenessContext(Handle);
IMPORT int SetThreadDpiHostingBehavior(int);
IMPORT Handle GetThreadDpiAwarenessContext(void);
IMPORT int GetThreadDpiHostingBehavior(void);
IMPORT Handle GetWindowDpiAwarenessContext(Handle);
IMPORT int GetAwarenessFromDpiAwarenessContext(Handle);
IMPORT int AreDpiAwarenessContextsEqual(Handle, Handle);
IMPORT Handle GetDesktopWindow(void);
IMPORT Handle GetDC(Handle);
IMPORT int ReleaseDC(Handle, Handle);
IMPORT int GetDeviceCaps(Handle, int);
IMPORT int GetClientRect(Handle, int *);
IMPORT unsigned short RegisterClassExA(const void *);
IMPORT Handle CreateWindowExA(UINT, const char *, const char *, UINT, int, int,
                              int, int, Handle, Handle, Handle, void *);
IMPORT int SetDIBitsToDevice(Handle, int, int, UINT, UINT, int, int, UINT, UINT,
                             const void *, const void *, UINT);
IMPORT void PostQuitMessage(int);
IMPORT Handle CreateDialogIndirectParamW(Handle, const void *, Handle, Handle (*)(Handle, UINT, Handle, Handle), Handle);
IMPORT Handle GetDlgItem(Handle, int);
IMPORT Handle SendMessageW(Handle, UINT, Handle, Handle);
IMPORT int GetDialogBaseUnits(void);
IMPORT int MapDialogRect(Handle, int *);
IMPORT int DestroyWindow(Handle);
IMPORT int GetObjectW(Handle, int, void *);
IMPORT Handle CreateCompatibleDC(Handle);
IMPORT Handle SelectObject(Handle, Handle);
IMPORT int GetTextExtentPoint32W(Handle, const unsigned short *, int, int *);
IMPORT int DeleteDC(Handle);

// A native widget stores whole logical pixels. GetClientRect returns the
// physical extent from origin zero, independently of dialog-unit rounding.
static int widget_extent(int pixels) {
  const int logical = (pixels * 96 + DPI / 2) / DPI;
  return (logical * DPI + 48) / 96;
}

// A classic DLGTEMPLATE with DS_SETFONT and one push button.
static void check_dialog(int points) {
  static _Alignas(4) unsigned short dialog[] = {
    0x40, 0x80c8, 0, 0, 1, 0, 0, 120, 80, 0, 0, 0, 8,
    'M','S',' ','S','a','n','s',' ','S','e','r','i','f',0, 0,
    0, 0x5001, 0, 0, 8, 8, 40, 16, 42,
    0xffff, 0x80, 'O', 'K', 0, 0,
  };
  dialog[12] = points;
  Handle h = CreateDialogIndirectParamW(0, dialog, 0, 0, 0);
  Handle button = GetDlgItem(h, 42);
  if (!h || !button || GetDpiForWindow(h) != DPI || GetDpiForWindow(button) != DPI)
    ExitProcess(37);
  Handle font = SendMessageW(h, 0x31, 0, 0); // WM_GETFONT
  struct { int height, rest[6]; unsigned short face[32]; } lf;
  if (!font || SendMessageW(button, 0x31, 0, 0) != font ||
      GetObjectW(font, sizeof lf, &lf) != sizeof lf || lf.height != -(points * DPI + 36) / 72)
    ExitProcess(38);
  for (UINT i = 0; i < 14; ++i)
    if (lf.face[i] != dialog[13 + i]) ExitProcess(39);

  // The legacy 8 pt raster font has a 6 x 13 base at 96 DPI.
  int x = (6 * DPI + 48) / 96, y = (13 * DPI + 48) / 96;
  if (points != 8) {
    // For outline fonts measure the average width and full line independently.
    Handle dc = CreateCompatibleDC(0);
    int size[2];
    if (!dc || !SelectObject(dc, font) ||
        !GetTextExtentPoint32W(dc, L"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz", 52, size) ||
        !DeleteDC(dc) || size[0] < 26 || size[1] < 1)
      ExitProcess(40);
    x = (size[0] / 26 + 1) / 2;
    y = size[1];
  }
  int units[4] = {-6, -12, 6, 12};
  int dx = (3 * x + 1) / 2, dy = (3 * y + 1) / 2;
  if (!MapDialogRect(h, units) || units[0] != -dx || units[1] != -dy ||
      units[2] != dx || units[3] != dy)
    ExitProcess(41);
  int rect[4];
  if (!GetClientRect(h, rect) || rect[2] != 30 * x || rect[3] != 10 * y ||
      !GetClientRect(button, rect) || rect[2] != widget_extent(10 * x) || rect[3] != widget_extent(2 * y))
    ExitProcess(42);
  if (!DestroyWindow(h)) ExitProcess(43);
}

static Handle window_proc(Handle window, UINT msg, Handle wp, Handle lp) {
  return msg == 0x81; // Accept WM_NCCREATE.
}

static UINT check_sibling(void *context) {
  Handle helper = (Handle)context;
  if (GetThreadDpiAwarenessContext() != (Handle)-2 ||
      GetWindowDpiAwarenessContext(helper) != (Handle)-1 ||
      GetDpiForSystem() != DPI)
    return 1;
  return 0;
}

// DXVK's Win32 presenter draws on a thread without a window or message loop.
static UINT present_from_worker(void *context) {
  Handle window = (Handle)context;
  Handle dc = GetDC(window);
  if (!dc || GetDC(0x3fffffff)) return 1;
  static UINT pixels[480 * 240];
  static const UINT info[10] = {40, 480, 240, 0x200001};
  if (SetDIBitsToDevice(dc, 0, 0, 479, 240, 0, 0, 0, 240, pixels, info, 0) ||
      SetDIBitsToDevice(dc, 0, 0, 480, 240, 0, 0, 0, 240, 0, info, 0))
    return 2;
  if (SetDIBitsToDevice(dc, 0, 0, 480, 240, 0, 0, 0, 240, pixels, info, 0) != 240 ||
      !ReleaseDC(window, dc))
    return 3;
  return 0;
}

// An image larger than the client area is clipped and still counts all
// of its scan lines. The green edge outside must never reach the window.
static int present_oversized(Handle dc) {
  static UINT pixels[500 * 260];
  for (int up = 0; up < 2; up++) {
    const UINT info[10] = {40, 500, up ? 260 : -260, 0x200001};
    for (UINT y = 0; y < 260; y++)
      for (UINT x = 0; x < 500; x++)
        pixels[(up ? 259 - y : y) * 500 + x] = x < 480 && y < 240 ? 0x2040c0 : 0x00ff00;
    if (SetDIBitsToDevice(dc, 0, 0, 500, 260, 0, 0, 0, 260, pixels, info, 0) != 260)
      return 0;
  }
  return 1;
}

static UINT oversized_from_worker(void *context) {
  Handle dc = GetDC((Handle)context);
  return dc && present_oversized(dc) && ReleaseDC((Handle)context, dc) ? 0 : 4;
}

void mainCRTStartup(void) {
  Handle dc;
  int level = 99;
  Handle scaling = LoadLibraryA("api-ms-win-shcore-scaling-l1-1-1.dll");
  UINT (*query)(Handle, int *) = GetProcAddress(scaling, "GetProcessDpiAwareness");
  UINT (*set)(int) = GetProcAddress(scaling, "SetProcessDpiAwareness");
  UINT (*direct)(int) = GetProcAddress(LoadLibraryA("shcore.dll"), "SetProcessDpiAwareness");
  if (!set || !direct || set(-1) != 0x80070057 || direct(3) != 0x80070057 ||
      direct(2) != 0x80070032)
    ExitProcess(32);
  if (!scaling || !query || query(0, 0) != 0x80070057 ||
      query((Handle)-2, &level) != 0x80070057 || level != 99)
    ExitProcess(23);
  if (GetThreadDpiHostingBehavior() || GetWindowDpiAwarenessContext(0) ||
      GetWindowDpiAwarenessContext((Handle)-99) ||
      GetAwarenessFromDpiAwarenessContext(0) != -1 ||
      GetAwarenessFromDpiAwarenessContext((Handle)-5) != 0 ||
      GetAwarenessFromDpiAwarenessContext((Handle)-4) != 2 ||
      GetAwarenessFromDpiAwarenessContext((Handle)-3) != 2 ||
      AreDpiAwarenessContextsEqual((Handle)-3, (Handle)-4))
    ExitProcess(20);
#ifdef DPI_MANIFEST
  if (set(0) != 0x80070005 || !IsProcessDPIAware() || SetProcessDpiAwarenessContext((Handle)-1))
    ExitProcess(19);
#else
  if (query(0, &level) || level != 0)
    ExitProcess(24);
  if (GetThreadDpiAwarenessContext() != (Handle)-1 ||
      GetAwarenessFromDpiAwarenessContext(GetThreadDpiAwarenessContext()) != 0)
    ExitProcess(21);
  if (IsProcessDPIAware() || GetDpiForSystem() != 96 || GetDpiForWindow(0))
    ExitProcess(10);
  dc = GetDC(0);
  if (!dc || GetDeviceCaps(dc, 88) != 96 ||
      GetDeviceCaps(dc, 8) != (SCREEN_W * 96 + DPI / 2) / DPI ||
      GetDeviceCaps(dc, 10) != (SCREEN_H * 96 + DPI / 2) / DPI ||
      GetDeviceCaps(dc, 118) != SCREEN_W ||
      GetDeviceCaps(dc, 117) != SCREEN_H || !ReleaseDC(0, dc))
    ExitProcess(11);
  Handle desktop = GetDesktopWindow();
  dc = GetDC(desktop);
  if (!desktop || !dc || GetDeviceCaps(dc, 88) != 96 ||
      GetDeviceCaps(dc, 118) != SCREEN_W || !ReleaseDC(desktop, dc))
    ExitProcess(31);
  if (GetSystemMetrics(11) != 32 || GetSystemMetricsForDpi(11, 144) != 48)
    ExitProcess(12);
  if (SetProcessDpiAwarenessContext((Handle)-4)) ExitProcess(13);
#ifdef DPI_SHCORE
  if (direct(1)) ExitProcess(33);
#else
  if (!SetProcessDPIAware()) ExitProcess(13);
#endif
  if (set(1) != 0x80070005 ||
      !IsProcessDPIAware() || SetProcessDpiAwarenessContext((Handle)-1))
    ExitProcess(13);
#endif
  if (GetDpiForSystem() != DPI || GetSystemMetrics(11) != 32 * DPI / 96 ||
      GetSystemMetrics(0) != SCREEN_W || GetSystemMetrics(1) != SCREEN_H)
    ExitProcess(14);
  static const char name[] = "DPI";
  static const Handle cls[10] = {80, (Handle)window_proc, 0, 0, 0,
                                 0, 0, 0, (Handle)name, 0};
  if (!RegisterClassExA(cls))
    ExitProcess(15);
  Handle window = CreateWindowExA(0, name, name, 0x10000000, 0, 0, 480, 240,
                                  0, 0, 0, 0);
  int rect[4];
  if (!window || GetDpiForWindow(window) != DPI ||
      !GetClientRect(window, rect) || rect[2] != 480 || rect[3] != 240)
    ExitProcess(16);
  if (GetDialogBaseUnits() != (((16 * DPI + 48) / 96 << 16) | ((8 * DPI + 48) / 96))) ExitProcess(44);
  check_dialog(8);
  check_dialog(12);
  Handle process = OpenProcess(0x1000, 0, GetCurrentProcessId());
  if (!process || query(process, &level) || level != 1 || !CloseHandle(process) ||
      GetProcessDpiAwareness((Handle)-1, &level) || level != 1)
    ExitProcess(25);
  Handle context = GetWindowDpiAwarenessContext(window);
  if (context != (Handle)-2 || GetAwarenessFromDpiAwarenessContext(context) != 1 ||
      !AreDpiAwarenessContextsEqual(context, GetThreadDpiAwarenessContext()))
    ExitProcess(22);
  // Every change returns the previous behavior of the thread.
  if (SetThreadDpiHostingBehavior(0) || SetThreadDpiHostingBehavior(1) ||
      SetThreadDpiHostingBehavior(99) != -1 || GetThreadDpiHostingBehavior() != 1 ||
      SetThreadDpiHostingBehavior(0) != 1 || GetThreadDpiHostingBehavior() ||
      SetThreadDpiAwarenessContext(0) || SetThreadDpiAwarenessContext((Handle)-4))
    ExitProcess(26);
  // A program may switch to every context that is said to be valid.
  for (long long i = 0; i >= -6; --i) {
    Handle before = GetThreadDpiAwarenessContext(), kind = (Handle)i;
    Handle last = SetThreadDpiAwarenessContext(kind);
    if (IsValidDpiAwarenessContext(kind) != (last != 0) ||
        GetThreadDpiAwarenessContext() != (last ? kind : before) ||
        (last && SetThreadDpiAwarenessContext(before) != kind))
      ExitProcess(36);
  }
  Handle old = SetThreadDpiAwarenessContext((Handle)-1);
  if (old != (Handle)-2 || GetThreadDpiAwarenessContext() != (Handle)-1 ||
      GetDpiForSystem() != 96 || GetSystemMetrics(11) != 32 ||
      GetDpiForWindow(window) != DPI || GetWindowDpiAwarenessContext(window) != old ||
      GetProcessDpiAwareness(0, &level) || level != 1)
    ExitProcess(27);
  Handle helper = CreateWindowExA(0, name, name, 0, 0, 0, 0, 0,
                                  (Handle)-3, 0, 0, 0);
  if (!helper || GetWindowDpiAwarenessContext(helper) != (Handle)-1)
    ExitProcess(28);
  Handle worker = CreateThread(0, 0, check_sibling, (void *)helper, 0, 0);
  UINT code = 123;
  if (!worker || WaitForSingleObject(worker, 5000) ||
      !GetExitCodeThread(worker, &code) || code || !CloseHandle(worker))
    ExitProcess(29);
  if (SetThreadDpiAwarenessContext(old) != (Handle)-1 ||
      GetThreadDpiAwarenessContext() != old || GetDpiForSystem() != DPI ||
      GetWindowDpiAwarenessContext(helper) != (Handle)-1)
    ExitProcess(30);
  worker = CreateThread(0, 0, present_from_worker, (void *)window, 0, 0);
  if (!worker || WaitForSingleObject(worker, 5000) ||
      !GetExitCodeThread(worker, &code) || code || !CloseHandle(worker))
    ExitProcess(34);
  worker = CreateThread(0, 0, oversized_from_worker, (void *)window, 0, 0);
  if (!worker || WaitForSingleObject(worker, 5000) ||
      !GetExitCodeThread(worker, &code) || code || !CloseHandle(worker))
    ExitProcess(35);
  dc = GetDC(window);
  if (!dc || GetDeviceCaps(dc, 90) != DPI || GetDeviceCaps(dc, 8) != SCREEN_W)
    ExitProcess(17);
  static UINT pixels[480 * 240];
  for (UINT i = 0; i < 480 * 240; i++)
    pixels[i] = (i & 1) ? 0xff0000 : 0x00ff00;
  static const UINT info[10] = {40, 480, -240, 0x200001};
  if (SetDIBitsToDevice(dc, 0, 0, 480, 240, 0, 0, 0, 240, pixels, info, 0) !=
          240 ||
      !present_oversized(dc) || !ReleaseDC(window, dc))
    ExitProcess(18);
#ifdef DPI_MANIFEST
  const char message[] = "WXE_MANIFEST_DPI_OK\r\n";
#else
  const char message[] = "WXE_DPI_OK\r\n";
#endif
  UINT count;
  WriteFile(GetStdHandle((UINT)-11), message, sizeof(message) - 1, &count, 0);
  Sleep(4000);
  PostQuitMessage(0);
  ExitProcess(0);
}
