// SPDX-License-Identifier: MIT
// Draws the committed visuals of a tree into the picture of a window.
#pragma once
#include "visual.h"

void draw_tree(const Visual *root, uint32_t *out, int w, int h);
