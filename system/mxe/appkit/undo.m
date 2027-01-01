// The undo manager of a window, which its views find along the responders.
#import "kit.h"

@implementation NSResponder (NSUndoSupport)
- (NSUndoManager *)undoManager { return [[self nextResponder] undoManager]; }
@end

@implementation NSWindow (NSUndoSupport)
- (NSUndoManager *)undoManager {
  static char key;
  id d = [self delegate];
  NSUndoManager *u = [d respondsToSelector:@selector(windowWillReturnUndoManager:)] ? [d windowWillReturnUndoManager:self] : nil;
  if (u) return u;
  d = [[self windowController] document];
  if ([d isKindOfClass:[NSDocument class]] && (u = [d undoManager])) return u;
  if (!(u = objc_getAssociatedObject(self, &key))) {
    u = [[[NSUndoManager alloc] init] autorelease];
    objc_setAssociatedObject(self, &key, u, OBJC_ASSOCIATION_RETAIN);
  }
  return u;
}
- (void)undo:(id)s { [[self undoManager] undo]; }
- (void)redo:(id)s { [[self undoManager] redo]; }
@end

BOOL undo_item(NSMenuItem *i, NSUndoManager *u) {
  BOOL back = [i action] == @selector(undo:);
  [i setTitle:back ? [u undoMenuItemTitle] : [u redoMenuItemTitle]];
  return back ? [u canUndo] : [u canRedo];
}
