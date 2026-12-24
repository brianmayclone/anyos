/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSViews.h>
#import <Foundation/NSUndoManager.h>
@interface NSResponder (NSUndoSupport)
@property (nullable, readonly, strong) NSUndoManager *undoManager;
@end
@interface NSWindow (NSUndoSupport)
- (BOOL)validateMenuItem:(nonnull NSMenuItem *)i;
- (void)undo:(nullable id)s;
- (void)redo:(nullable id)s;
@end
