// Documents own their window controllers. The links back are non-owning.
// Files and their dialogs are in documentfiles.m, menus in documentmenu.m.
#import "document.h"

@implementation NSDocument
- (instancetype)init {
  if ((self = [super init])) _controllers = [[NSMutableArray alloc] init];
  return self;
}
- (void)dealloc {
  for (NSWindowController *c in _controllers) if (c.document == self) c.document = nil;
  [_controllers release];
  [[NSNotificationCenter defaultCenter] removeObserver:self];
  [_undo release];
  [_name release];
  [_fileURL release];
  [_fileType release];
  [super dealloc];
}
- (NSString *)displayName { return _name ?: [[_fileURL path] lastPathComponent] ?: _untitled > 1 ? [NSString stringWithFormat:@"Untitled %lu", (unsigned long)_untitled] : @"Untitled"; }
- (void)setFileURL:(NSURL *)u {
  if (_fileURL != u) { [_fileURL release]; _fileURL = [u copy]; }
  [self _told];
}
- (void)setDisplayName:(NSString *)name {
  if (_name != name) { [_name release]; _name = [name copy]; }
  [self _told];
}
- (BOOL)isDocumentEdited { return _differentSource || _changes != 0; }
- (void)updateChangeCount:(NSDocumentChangeType)change {
  switch (change) {
    // A new change after undoing past the saved state: no undo or redo leads back to the file.
    case NSChangeDone: if (_changes < 0) _differentSource = YES; ++_changes; break;
    case NSChangeRedone: ++_changes; break;
    case NSChangeUndone: --_changes; break;
    case NSChangeReadOtherContents: _differentSource = YES; break;
    case NSChangeCleared: _differentSource = NO; _changes = 0; break;
    case NSChangeAutosaved: break;
  }
  [self _told];
}
- (NSArray *)windowControllers { return [[_controllers copy] autorelease]; }
- (void)addWindowController:(NSWindowController *)controller {
  if (!controller || [_controllers indexOfObjectIdenticalTo:controller] != NSNotFound) return;
  [_controllers addObject:controller];
  id previous = controller.document;
  if (previous != self && [previous isKindOfClass:[NSDocument class]]) [previous removeWindowController:controller];
  controller.document = self;
  [self _told];
}
- (void)removeWindowController:(NSWindowController *)controller {
  if (controller.document == self) controller.document = nil;
  [_controllers removeObjectIdenticalTo:controller];
}
- (NSString *)windowNibName { return nil; }
- (void)makeWindowControllers {
  NSString *name = self.windowNibName;
  if (name) [self addWindowController:[[[NSWindowController alloc] initWithWindowNibName:name owner:self] autorelease]];
}
- (void)showWindows {
  for (NSWindowController *c in self.windowControllers) [c showWindow:self];
}
- (void)close {
  if (_closing) return;
  _closing = YES;
  // Closing a window may reenter the document or release the last owner.
  [[self retain] autorelease];
  for (NSWindowController *c in self.windowControllers) {
    if (c.document != self) continue;
    [c close];
    [self removeWindowController:c];
  }
  [self.mxeOwner removeDocument:self];
  _closing = NO;
}
@end

// The first one of a program is the shared one, also when it is of a subclass
// and comes from an interface file.
static NSDocumentController *first;
@implementation NSDocumentController { NSMutableArray *_recent, *_documents; }
+ (NSDocumentController *)sharedDocumentController {
  if (!first) [[[self alloc] init] release];
  return first;
}
// For the actions of a menu. Asking for it does not make one.
NSDocumentController *document_controller(void) { return first; }
- (id)init { if ((self = [super init])) { if (!first) first = [self retain]; _documents = [[NSMutableArray alloc] init]; _recent = [[NSMutableArray alloc] init]; for (NSString *p in [[NSUserDefaults standardUserDefaults] stringArrayForKey:@"NSRecentDocuments"]) [_recent addObject:[NSURL fileURLWithPath:p]]; } return self; }
- (void)_keep { NSMutableArray *a = [NSMutableArray array]; for (NSURL *u in _recent) [a addObject:[u path]]; [[NSUserDefaults standardUserDefaults] setObject:a forKey:@"NSRecentDocuments"]; }
- (NSArray *)recentDocumentURLs { return [[_recent copy] autorelease]; } - (void)noteNewRecentDocumentURL:(NSURL *)u { if (![u isFileURL]) return; [[u retain] autorelease]; [_recent removeObject:u]; [_recent insertObject:u atIndex:0]; if ([_recent count] > 10) [_recent removeLastObject]; [self _keep]; } - (void)clearRecentDocuments:(id)s { [_recent removeAllObjects]; [self _keep]; }
- (void)dealloc {
  [_documents release];
  [_recent release];
  [super dealloc];
}
- (NSArray *)documents { return [[_documents copy] autorelease]; }
- (void)addDocument:(NSDocument *)document {
  if (!document || document.mxeOwner == self) return;
  [_documents addObject:document];
  [document.mxeOwner removeDocument:document];
  document.mxeOwner = self;
}
- (void)removeDocument:(NSDocument *)document {
  if (document.mxeOwner != self) return;
  document.mxeOwner = nil;
  [_documents removeObjectIdenticalTo:document];
}
- (NSDocument *)documentForURL:(NSURL *)url {
  for (NSDocument *doc in _documents) if ([doc.fileURL isEqual:url]) return doc;
  return nil;
}
@end
