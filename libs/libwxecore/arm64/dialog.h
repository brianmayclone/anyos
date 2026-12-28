// SPDX-License-Identifier: MIT
typedef uint8_t u8;
#define _M_X64 1
#include "../win32/news.h"
#undef _M_X64
IMPORT int WxeWindowRelation(H, int, H);
IMPORT int WxeEnableWindow(H, int);
H GetFocus(void);
H SetFocus(H);
H GetParent(H);
H GetDlgItem(H,int);
H GetNextDlgTabItem(H,H,int);
short GetKeyState(int);
H SendMessageA(H,u32,H,H);
u32 wxe_loop_pause(void);
#define loop_pause wxe_loop_pause
#include "dialog_shared.h"
