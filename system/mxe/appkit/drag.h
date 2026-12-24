// Dragging between the desktop and views.
#pragma once
#import "view.h"
PRIVATE void drag_event(const Event *e, NSString *text);
PRIVATE void drag_window(uint32_t window); // a new one on the desktop
PRIVATE BOOL drag_begin(NSArray *items, id source, NSImage *image, NSPoint hot);
// From the application: the canvas with the left button down, or 0.
PRIVATE uint32_t drag_canvas(void);
PRIVATE void drag_pointer(NSPoint p);
PRIVATE void drag_over(void);
