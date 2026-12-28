// Shared by all that sets text.
#pragma once
#import "view.h"

// CoreText has names of its own for colours. Parts without a font get the usual one.
NSAttributedString *for_core_text(NSAttributedString *s);
// Draws a line with shadows and strokes. `at` is the start of its base line, y runs upwards.
void draw_line(CTLineRef l, CGPoint at, CGContextRef c);
