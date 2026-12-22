// SPDX-License-Identifier: MIT
// Win64 backend using a real message loop and top-down GDI DIBs.
#include "editor.h"
typedef unsigned long long Word;
typedef void *Handle;
typedef Word (*WndProc)(Handle, unsigned, Word, Word);
typedef struct {
  unsigned style;
  WndProc proc;
  int cls_extra, win_extra;
  Handle instance, icon, cursor, background;
  const char *menu, *name;
} Class;
typedef struct {
  Handle hwnd;
  unsigned id;
  Word wparam, lparam;
  unsigned time;
  int x, y;
  unsigned priv;
} Message;
typedef struct {
  unsigned size;
  int width, height;
  unsigned short planes, bpp;
  unsigned rest[5];
} BitmapInfo;
#define IMPORT __declspec(dllimport)
IMPORT unsigned short RegisterClassA(const Class *);
IMPORT Handle CreateWindowExA(unsigned, const char *, const char *, unsigned,
                              int, int, int, int, Handle, Handle, Handle,
                              void *);
IMPORT int ShowWindow(Handle, int);
IMPORT Handle GetDC(Handle);
IMPORT int AdjustWindowRect(int *, unsigned, int);
IMPORT int GetMessageA(Message *, Handle, unsigned, unsigned);
IMPORT Word DispatchMessageA(const Message *);
IMPORT Word DefWindowProcA(Handle, unsigned, Word, Word);
IMPORT void PostQuitMessage(int);
IMPORT unsigned SetDIBitsToDevice(Handle, int, int, unsigned, unsigned, int,
                                  int, unsigned, unsigned, const void *,
                                  const BitmapInfo *, unsigned);
IMPORT Handle CreateFileA(const char *, unsigned, unsigned, void *, unsigned,
                          unsigned, Handle);
IMPORT int WriteFile(Handle, const void *, unsigned, unsigned *, void *);
IMPORT int CloseHandle(Handle);
IMPORT void ExitProcess(unsigned);
static int save_bitmap(void) {
  unsigned written = 0;
  Handle f = CreateFileA("C:\\mosaic.bmp", 0x40000000, 0, 0, 2, 128, 0);
  if (f == (Handle)-1)
    return 0;
  encode();
  int ok = WriteFile(f, bitmap, sizeof bitmap, &written, 0);
  CloseHandle(f);
  return ok && written == sizeof bitmap;
}
static Word window(Handle hwnd, unsigned msg, Word w, Word l) {
  static const BitmapInfo info = {40, W, -H, 1, 32, {0}};
  switch (msg) {
  case 15:
    break;
  case 16:
    PostQuitMessage(0);
    return 0;
  case 0x100:
    if (w == 27 || w == 'Q') {
      PostQuitMessage(0);
      return 0;
    }
    key((int)w);
    break;
  case 0x201:
    pointer((short)l, (short)(l >> 16), 1);
    break;
  case 0x202:
    dragging = 0;
    return 0;
  case 0x200:
    if (!dragging)
      return 0;
    pointer((short)l, (short)(l >> 16), 0);
    break;
  default:
    return DefWindowProcA(hwnd, msg, w, l);
  }
  render();
  if (SetDIBitsToDevice(GetDC(hwnd), 0, 0, W, H, 0, 0, 0, H, frame, &info, 0) !=
      H)
    PostQuitMessage(93);
  return 0;
}
void mainCRTStartup(void) {
  static const Class cls = {.proc = window, .name = "Mosaic"};
  Message msg;
  landscape();
  if (!RegisterClassA(&cls))
    ExitProcess(91);
  // The canvas is the client area. The frame comes on top of it.
  int r[4] = {0, 0, W, H};
  if (!AdjustWindowRect(r, 0x00cf0000, 0))
    ExitProcess(95);
  Handle hwnd = CreateWindowExA(0, cls.name, "Mosaic Studio  /  Windows", 0x00cf0000,
                                40, 40, r[2] - r[0], r[3] - r[1], 0, 0, 0, 0);
  if (!hwnd)
    ExitProcess(92);
  ShowWindow(hwnd, 5);
  int status;
  while ((status = GetMessageA(&msg, 0, 0, 0)) > 0)
    DispatchMessageA(&msg);
  ExitProcess(status < 0 ? 94 : (unsigned)msg.wparam);
}
