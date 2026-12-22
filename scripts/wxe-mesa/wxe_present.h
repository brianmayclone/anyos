// SPDX-License-Identifier: MIT
#ifndef WXE_PRESENT_H
#define WXE_PRESENT_H
#include "d3dadapter/present.h"
struct pipe_context;
struct pipe_resource;
struct pipe_screen;

// A window buffer keeps a reference on its display target.
D3DWindowBuffer *wxe_window_buffer(struct pipe_resource *res);
HRESULT wxe_present(ID3DPresent *present, struct pipe_screen *screen, struct pipe_context *pipe,
                    D3DWindowBuffer *buffer, HWND window, const RECT *dst);
#endif
