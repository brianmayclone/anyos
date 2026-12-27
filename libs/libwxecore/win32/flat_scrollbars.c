// SPDX-License-Identifier: MIT
// comctl32.dll: flat scroll bars. As in version 6 of the library there are
// none, and the functions work on the usual ones. Shared by PE32 and PE32+.
#include "dispatcher.h"
#ifdef _M_IX86
#define API __stdcall
#else
#define API
#endif
typedef uintptr_t Hwnd;
int API GetScrollInfo(Hwnd, int, void *);
int API SetScrollInfo(Hwnd, int, const void *, int);
int API GetScrollPos(Hwnd, int);
int API SetScrollPos(Hwnd, int, int, int);
int API GetScrollRange(Hwnd, int, int *, int *);
int API SetScrollRange(Hwnd, int, int, int, int);
int API ShowScrollBar(Hwnd, int, int);
int API EnableScrollBar(Hwnd, u32, u32);

int WIN(InitializeFlatSB, 4) InitializeFlatSB(Hwnd h) { return (void)h, 0; }
int WIN(UninitializeFlatSB, 4) UninitializeFlatSB(Hwnd h) { return (void)h, 1; } // S_FALSE: there was none
int WIN(FlatSB_GetScrollProp, 12) FlatSB_GetScrollProp(Hwnd h, int property, int *out) {
    return (void)h, (void)property, (void)out, 0;
}
int WIN(FlatSB_SetScrollProp, 16) FlatSB_SetScrollProp(Hwnd h, u32 property, intptr_t value, int redraw) {
    return (void)h, (void)property, (void)value, (void)redraw, 0;
}
int WIN(FlatSB_GetScrollInfo, 12) FlatSB_GetScrollInfo(Hwnd h, int bar, void *info) { return GetScrollInfo(h, bar, info); }
int WIN(FlatSB_SetScrollInfo, 16) FlatSB_SetScrollInfo(Hwnd h, int bar, const void *info, int redraw) {
    return SetScrollInfo(h, bar, info, redraw);
}
int WIN(FlatSB_GetScrollPos, 8) FlatSB_GetScrollPos(Hwnd h, int bar) { return GetScrollPos(h, bar); }
int WIN(FlatSB_SetScrollPos, 16) FlatSB_SetScrollPos(Hwnd h, int bar, int at, int redraw) {
    return SetScrollPos(h, bar, at, redraw);
}
int WIN(FlatSB_GetScrollRange, 16) FlatSB_GetScrollRange(Hwnd h, int bar, int *low, int *high) {
    return GetScrollRange(h, bar, low, high);
}
int WIN(FlatSB_SetScrollRange, 20) FlatSB_SetScrollRange(Hwnd h, int bar, int low, int high, int redraw) {
    return SetScrollRange(h, bar, low, high, redraw);
}
int WIN(FlatSB_ShowScrollBar, 12) FlatSB_ShowScrollBar(Hwnd h, int bar, int show) { return ShowScrollBar(h, bar, show); }
int WIN(FlatSB_EnableScrollBar, 12) FlatSB_EnableScrollBar(Hwnd h, int bar, u32 arrows) {
    return EnableScrollBar(h, (u32)bar, arrows);
}
