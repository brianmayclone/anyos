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
PRIVATE NSDocumentController *document_controller(void); // nil while there is none
@interface NSUndoManager (MXEKit)
- (BOOL)_endsWith:(id)object; // the newest action has this object and may still grow
- (BOOL)_closedChange; // the group that was closed last holds actions
@end
PRIVATE BOOL undo_item(NSMenuItem *i, NSUndoManager *u); // sets its title too
