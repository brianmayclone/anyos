// Shared by the files of AppKit. References are counted by hand.
#pragma once
#import <AppKit/AppKit.h>
#include "display.h"
#include <math.h>
#include <objc/runtime.h>
#include <stdlib.h>
#define PRIVATE __attribute__((visibility("hidden")))
#define NAMED(k, v) NSString *const k = @v;
PRIVATE uint32_t argb(NSColor *c);
PRIVATE uint32_t next_number(void); // for windows and controls
PRIVATE BOOL undo_item(NSMenuItem *i, NSUndoManager *u); // sets its title too
