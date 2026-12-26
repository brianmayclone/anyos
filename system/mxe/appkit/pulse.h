// With MXE_DEBUG a line every few seconds says whether a program still draws.
#pragma once
#import <AppKit/AppKit.h>
void pulse_start(void);
void pulse_layer(void); // a layer of a view changed
void pulse_drawn(void); // the windows were looked at
void pulse_frame(void); // a picture went to the desktop
void pulse_event(NSUInteger type, NSWindow *w, NSWindow *modal);
void pulse_waits(NSUInteger mask, double left, BOOL running, BOOL modal); // the program asks for an event
