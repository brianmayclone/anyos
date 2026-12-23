// Stream between an Android app process and its desktop window.
// The app writes messages to AXE_OUT_FD and reads events from AXE_IN_FD.
#pragma once
#include <stdint.h>

struct axe_message { uint32_t type, length; };  // Followed by length bytes.
enum {
  AXE_FRAME = 1,  // axe_frame: the changed part of the current buffer.
  AXE_TITLE = 2, AXE_TOAST = 3, AXE_OPEN_URL = 4, AXE_CLIPBOARD = 5, AXE_IME = 6,
  AXE_READY = 7, AXE_FAILED = 8, AXE_ICON = 9, AXE_ORIENTATION = 10,
  AXE_BUFFER = 11,  // width, height; comes with a descriptor of BGRA memory.
};
struct axe_frame { uint32_t surface_width, surface_height, x, y, width, height; };

struct axe_event { int32_t type, a, b, c, d, reserved[3]; };
enum {
  AXE_POINTER = 1,  // a: 0 press, 1 release, 2 move. b, c: position.
  AXE_KEY = 2,      // a: action, b: Android key code, c: meta state, d: repeat.
  AXE_RESIZE = 3,   // a: width, b: height.
  AXE_CLOSE = 4, AXE_FOCUS = 5,
  AXE_SCROLL = 6,   // a, b: position, c: notches.
  AXE_BACK = 7,
  AXE_TEXT = 8,     // a: Unicode code point.
  AXE_CLIP = 9,     // a: length of the UTF-8 text that follows the event.
  AXE_FRAME_DONE = 100,
};
