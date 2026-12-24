// SPDX-License-Identifier: MIT
// GetDesktopWindow returns the pseudo-handle 1. It covers the screen, is
// always visible and belongs to the system, not to the asking process.
#pragma once
enum {
    DESKTOP_WINDOW = 1,
    DESKTOP_STYLE = (int)0x96000000, // WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN
    DESKTOP_PROCESS = 4,             // the system process
    DESKTOP_THREAD = 8,
};
#define DESKTOP_CLASS L"#32769"
