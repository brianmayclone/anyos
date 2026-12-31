// Reading and writing documents, and the questions that go with it. Programs
// override one method of a chain: files, then data, then the names from the
// time before URLs.
#import "document.h"
#import "view.h"
#include <objc/message.h>

static BOOL owns(id o, SEL s, Class base) { return class_getMethodImplementation(object_getClass(o), s) != class_getMethodImplementation(base, s); }
static NSError *failure(NSInteger code, NSURL *u) { return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:u ? [NSDictionary dictionaryWithObject:u forKey:NSURLErrorKey] : nil]; }
static BOOL fail(NSError **e, NSInteger code, NSURL *u) { if (e && !*e) *e = failure(code, u); return NO; }
enum { READ_UNKNOWN = 256, WRITE_UNKNOWN = 512, CANCELLED = 3072 };
typedef void (*Told)(id, SEL, id, BOOL, void *);
static void tell(id d, SEL s, id doc, BOOL y, void *x) { if (d && s) ((Told)objc_msgSend)(d, s, doc, y, x); }

@implementation NSDocument (NSDocumentFiles)
+ (BOOL)autosavesInPlace { return NO; } + (BOOL)preservesVersions { return [self autosavesInPlace]; } + (BOOL)autosavesDrafts { return NO; }
+ (NSArray *)_typesFor:(NSArray *)roles {
  NSMutableArray *a = [NSMutableArray array];
  for (NSDictionary *t in [[NSBundle mainBundle] objectForInfoDictionaryKey:@"CFBundleDocumentTypes"]) {
    NSString *role = [t objectForKey:@"CFBundleTypeRole"], *name = [t objectForKey:@"CFBundleTypeName"];
    if (name && [roles containsObject:role ? role : @"Editor"] && [[t objectForKey:@"NSDocumentClass"] isEqual:NSStringFromClass(self)]) [a addObject:name];
  }
  return a;
}
+ (NSArray *)readableTypes { return [self _typesFor:[NSArray arrayWithObjects:@"Editor", @"Viewer", nil]]; }
+ (NSArray *)writableTypes { return [self _typesFor:[NSArray arrayWithObject:@"Editor"]]; }
+ (BOOL)isNativeType:(NSString *)t { return [[self readableTypes] containsObject:t] && [[self writableTypes] containsObject:t]; }
- (NSArray *)writableTypesForSaveOperation:(NSSaveOperationType)how { return [[self class] writableTypes]; }

- (id)initWithType:(NSString *)t error:(NSError **)e { if ((self = [self init])) [self setFileType:t]; return self; }
- (id)initWithContentsOfURL:(NSURL *)u ofType:(NSString *)t error:(NSError **)e {
  if (!(self = [self init])) return nil;
  [self setFileType:t];
  [self setFileURL:u];
  if (![self readFromURL:u ofType:t error:e]) { [self release]; return nil; }
  [self _dated:u];
  return self;
}

// ---- Changes. The undo manager reports them, or the program does.
- (BOOL)hasUndoManager { return !_noUndo; }
- (void)setHasUndoManager:(BOOL)y { _noUndo = !y; if (!y) [self setUndoManager:nil]; }
- (NSUndoManager *)undoManager {
  if (!_undo && !_noUndo) [self setUndoManager:[[[NSUndoManager alloc] init] autorelease]];
  return _undo;
}
- (void)setUndoManager:(NSUndoManager *)u {
  if (u == _undo) return;
  NSNotificationCenter *c = [NSNotificationCenter defaultCenter];
  NSString *const names[] = {NSUndoManagerDidCloseUndoGroupNotification, NSUndoManagerDidUndoChangeNotification, NSUndoManagerDidRedoChangeNotification};
  static const char *const does[] = {"_undoGrew:", "_undoBack:", "_undoAgain:"};
  for (int i = 0; i < 3; i++) {
    if (_undo) [c removeObserver:self name:names[i] object:_undo];
    if (u) [c addObserver:self selector:sel_registerName(does[i]) name:names[i] object:u];
  }
  [_undo autorelease];
  _undo = [u retain];
}
- (void)_undoGrew:(NSNotification *)n { if (![_undo isUndoing] && ![_undo isRedoing] && ![_undo groupingLevel] && [_undo _closedChange]) [self updateChangeCount:NSChangeDone]; }
- (void)_undoBack:(NSNotification *)n { [self updateChangeCount:NSChangeUndone]; }
- (void)_undoAgain:(NSNotification *)n { [self updateChangeCount:NSChangeRedone]; }
- (void)_told {
  const BOOL edited = [self isDocumentEdited];
  for (NSWindowController *c in _controllers) { [c synchronizeWindowTitleWithDocumentName]; [c setDocumentEdited:edited]; }
}

// ---- Reading
static char date_key;
- (NSDate *)fileModificationDate { return objc_getAssociatedObject(self, &date_key); }
- (void)setFileModificationDate:(NSDate *)d { objc_setAssociatedObject(self, &date_key, d, OBJC_ASSOCIATION_COPY); }
- (void)_dated:(NSURL *)u { [self setFileModificationDate:[[[NSFileManager defaultManager] attributesOfItemAtPath:[u path] error:NULL] objectForKey:NSFileModificationDate]]; }
- (BOOL)readFromURL:(NSURL *)u ofType:(NSString *)t error:(NSError **)e {
  if (owns(self, @selector(readFromFile:ofType:), [NSDocument class])) return [self readFromFile:[u path] ofType:t] || fail(e, READ_UNKNOWN, u);
  NSData *d = [NSData dataWithContentsOfURL:u options:0 error:e];
  return d ? [self readFromData:d ofType:t error:e] || fail(e, READ_UNKNOWN, u) : fail(e, READ_UNKNOWN, u);
}
- (BOOL)readFromData:(NSData *)d ofType:(NSString *)t error:(NSError **)e { return [self loadDataRepresentation:d ofType:t] || fail(e, READ_UNKNOWN, [self fileURL]); }
- (BOOL)revertToContentsOfURL:(NSURL *)u ofType:(NSString *)t error:(NSError **)e {
  if (![self readFromURL:u ofType:t error:e]) return NO;
  [self setFileURL:u]; [self setFileType:t]; [self _dated:u];
  [_undo removeAllActions];
  [self updateChangeCount:NSChangeCleared];
  return YES;
}

// ---- Writing. The old file stays until the new one is complete.
- (NSData *)dataOfType:(NSString *)t error:(NSError **)e { NSData *d = [self dataRepresentationOfType:t]; if (!d) fail(e, WRITE_UNKNOWN, nil); return d; }
- (BOOL)writeToURL:(NSURL *)u ofType:(NSString *)t error:(NSError **)e {
  if (owns(self, @selector(writeToFile:ofType:), [NSDocument class])) return [self writeToFile:[u path] ofType:t] || fail(e, WRITE_UNKNOWN, u);
  NSData *d = [self dataOfType:t error:e];
  return d ? [d writeToURL:u options:NSDataWritingAtomic error:e] || fail(e, WRITE_UNKNOWN, u) : fail(e, WRITE_UNKNOWN, u);
}
- (BOOL)writeToURL:(NSURL *)u ofType:(NSString *)t forSaveOperation:(NSSaveOperationType)how originalContentsURL:(NSURL *)old error:(NSError **)e { return [self writeToURL:u ofType:t error:e]; }
- (BOOL)writeSafelyToURL:(NSURL *)u ofType:(NSString *)t forSaveOperation:(NSSaveOperationType)how error:(NSError **)e { return [self writeToURL:u ofType:t forSaveOperation:how originalContentsURL:[self fileURL] error:e]; }
- (BOOL)saveToURL:(NSURL *)u ofType:(NSString *)t forSaveOperation:(NSSaveOperationType)how error:(NSError **)e {
  if (!u || ![self writeSafelyToURL:u ofType:t forSaveOperation:how error:e]) return fail(e, WRITE_UNKNOWN, u);
  if (how == NSSaveToOperation || how == NSAutosaveElsewhereOperation) return YES;
  // A document with a file has its name.
  [self setDisplayName:nil];
  [self setFileURL:u]; [self setFileType:t]; [self _dated:u];
  [self updateChangeCount:NSChangeCleared];
  [[NSDocumentController sharedDocumentController] noteNewRecentDocument:self];
  return YES;
}
- (void)saveToURL:(NSURL *)u ofType:(NSString *)t forSaveOperation:(NSSaveOperationType)how completionHandler:(void (^)(NSError *))done {
  NSError *e = nil;
  const BOOL y = [self saveToURL:u ofType:t forSaveOperation:how error:&e];
  if (done) done(y ? nil : e ? e : failure(WRITE_UNKNOWN, u));
}
- (void)saveToURL:(NSURL *)u ofType:(NSString *)t forSaveOperation:(NSSaveOperationType)how delegate:(id)d didSaveSelector:(SEL)s contextInfo:(void *)x {
  [self saveToURL:u ofType:t forSaveOperation:how completionHandler:^(NSError *e) { if (e) [self presentError:e]; tell(d, s, self, !e, x); }];
}

// ---- The dialog for a file
- (BOOL)prepareSavePanel:(NSSavePanel *)p { return YES; }
- (BOOL)shouldRunSavePanelWithAccessoryView { return YES; } - (BOOL)keepBackupFile { return NO; }
- (BOOL)fileNameExtensionWasHiddenInLastRunSavePanel { return NO; } - (NSString *)fileTypeFromLastRunSavePanel { return [self fileType]; }
- (NSString *)fileNameExtensionForType:(NSString *)t saveOperation:(NSSaveOperationType)how {
  NSArray *a = [[NSDocumentController sharedDocumentController] fileExtensionsFromType:t];
  NSString *now = [[self fileURL] pathExtension];
  return [a containsObject:now] ? now : [a firstObject];
}
- (void)_pick:(NSSaveOperationType)how then:(void (^)(BOOL))done {
  NSSavePanel *p = [NSSavePanel savePanel];
  NSString *t = [self fileType], *x = [self fileNameExtensionForType:t saveOperation:how], *name = [self fileURL] ? [[self fileURL] lastPathComponent] : [self displayName];
  if (![self fileURL] && [x length] && ![x isEqual:@"*"]) name = [name stringByAppendingPathExtension:x];
  if ([self fileURL]) [p setDirectoryURL:[[self fileURL] URLByDeletingLastPathComponent]];
  [p setNameFieldStringValue:name];
  if ([x length] && ![x isEqual:@"*"]) [p setAllowedFileTypes:[[NSDocumentController sharedDocumentController] fileExtensionsFromType:t]];
  [p setAllowsOtherFileTypes:YES];
  if (![self prepareSavePanel:p]) { done(NO); return; }
  void (^chosen)(NSModalResponse) = ^(NSModalResponse r) {
    NSURL *u = [p URL];
    if (r != NSModalResponseOK || !u) { done(NO); return; }
    [self saveToURL:u ofType:t forSaveOperation:how completionHandler:^(NSError *e) { if (e) [self presentError:e]; done(!e); }];
  };
  NSWindow *w = [self windowForSheet];
  if (w && ![NSApp modalWindow]) [p beginSheetModalForWindow:w completionHandler:chosen]; else chosen([p runModal]);
}
- (void)runModalSavePanelForSaveOperation:(NSSaveOperationType)how delegate:(id)d didSaveSelector:(SEL)s contextInfo:(void *)x { [self _pick:how then:^(BOOL y) { tell(d, s, self, y, x); }]; }
- (void)saveDocumentWithDelegate:(id)d didSaveSelector:(SEL)s contextInfo:(void *)x {
  if ([self fileURL]) [self saveToURL:[self fileURL] ofType:[self fileType] forSaveOperation:NSSaveOperation delegate:d didSaveSelector:s contextInfo:x];
  else [self runModalSavePanelForSaveOperation:NSSaveAsOperation delegate:d didSaveSelector:s contextInfo:x];
}
- (void)saveDocument:(id)s { [self saveDocumentWithDelegate:nil didSaveSelector:NULL contextInfo:NULL]; }
- (void)saveDocumentAs:(id)s { [self runModalSavePanelForSaveOperation:NSSaveAsOperation delegate:nil didSaveSelector:NULL contextInfo:NULL]; }
- (void)saveDocumentTo:(id)s { [self runModalSavePanelForSaveOperation:NSSaveToOperation delegate:nil didSaveSelector:NULL contextInfo:NULL]; }
- (void)revertDocumentToSaved:(id)s {
  if (![self fileURL]) return;
  NSAlert *a = [[[NSAlert alloc] init] autorelease];
  a.messageText = [NSString stringWithFormat:@"Go back to the saved version of \u201c%@\u201d?", [self displayName]];
  a.informativeText = @"Your changes since then will be lost.";
  [a addButtonWithTitle:@"Revert"]; [a addButtonWithTitle:@"Cancel"];
  if ([a runModal] != NSAlertFirstButtonReturn) return;
  NSError *e = nil;
  if (![self revertToContentsOfURL:[self fileURL] ofType:[self fileType] error:&e]) [self presentError:e ? e : failure(READ_UNKNOWN, [self fileURL])];
}

// ---- Closing. Without an answer nothing is lost.
- (NSWindow *)windowForSheet { for (NSWindowController *c in _controllers) if ([c isWindowLoaded] && [[c window] isVisible]) return [c window]; return nil; }
- (NSAlert *)_question {
  NSAlert *a = [[[NSAlert alloc] init] autorelease];
  a.messageText = [NSString stringWithFormat:@"Do you want to save the changes in \u201c%@\u201d?", [self displayName]];
  a.informativeText = @"Your changes will be lost if you don\u2019t save them.";
  [a addButtonWithTitle:@"Save"]; [a addButtonWithTitle:@"Cancel"]; [a addButtonWithTitle:@"Don\u2019t Save"];
  return a;
}
- (void)canCloseDocumentWithDelegate:(id)d shouldCloseSelector:(SEL)s contextInfo:(void *)x {
  if (![self isDocumentEdited]) { tell(d, s, self, YES, x); return; }
  void (^answer)(NSModalResponse) = ^(NSModalResponse r) {
    if (r == NSAlertFirstButtonReturn) [self saveDocumentWithDelegate:d didSaveSelector:s contextInfo:x];
    else tell(d, s, self, r == NSAlertThirdButtonReturn, x);
  };
  NSWindow *w = [self windowForSheet];
  if (w) [[self _question] beginSheetModalForWindow:w completionHandler:answer]; else answer([[self _question] runModal]);
}
- (BOOL)_mayClose {
  if (![self isDocumentEdited]) return YES;
  [[self windowForSheet] makeKeyAndOrderFront:nil];
  const NSModalResponse r = [[self _question] runModal];
  if (r != NSAlertFirstButtonReturn) return r == NSAlertThirdButtonReturn;
  if ([self fileURL]) {
    NSError *e = nil;
    if ([self saveToURL:[self fileURL] ofType:[self fileType] forSaveOperation:NSSaveOperation error:&e]) return YES;
    [self presentError:e ? e : failure(WRITE_UNKNOWN, [self fileURL])];
    return NO;
  }
  // The dialog ends later. Then the user can quit again.
  [self saveDocument:nil];
  return ![self isDocumentEdited];
}
- (void)shouldCloseWindowController:(NSWindowController *)c delegate:(id)d shouldCloseSelector:(SEL)s contextInfo:(void *)x {
  NSUInteger others = 0;
  for (NSWindowController *o in _controllers) others += o != c;
  if (others && ![c shouldCloseDocument]) tell(d, s, self, YES, x); else [self canCloseDocumentWithDelegate:d shouldCloseSelector:s contextInfo:x];
}
- (void)_left:(NSWindowController *)c {
  if (!c || _closing || [_controllers indexOfObjectIdenticalTo:c] == NSNotFound) return;
  if ([_controllers count] == 1 || [c shouldCloseDocument]) { [self close]; return; }
  [self removeWindowController:c];
}
- (void)windowControllerWillLoadNib:(NSWindowController *)c { } - (void)windowControllerDidLoadNib:(NSWindowController *)c { }

- (NSError *)willPresentError:(NSError *)e { return e; }
- (BOOL)presentError:(NSError *)e { return [[NSDocumentController sharedDocumentController] presentError:[self willPresentError:e]]; }
- (BOOL)validateUserInterfaceItem:(id)i { return [i action] != @selector(revertDocumentToSaved:) || ([self fileURL] && [self isDocumentEdited]); }
- (BOOL)validateMenuItem:(NSMenuItem *)i { return [self validateUserInterfaceItem:i]; }
@end

@implementation NSDocument (NSDocumentOlder)
- (NSString *)fileName { return [[self fileURL] path]; }
- (void)setFileName:(NSString *)n { [self setFileURL:n ? [NSURL fileURLWithPath:n] : nil]; }
- (NSData *)dataRepresentationOfType:(NSString *)t { return nil; }
- (BOOL)loadDataRepresentation:(NSData *)d ofType:(NSString *)t { return NO; }
// Older documents override these and call them for the plain case.
- (BOOL)readFromFile:(NSString *)n ofType:(NSString *)t { NSData *d = [NSData dataWithContentsOfFile:n]; return d && [self readFromData:d ofType:t error:NULL]; }
- (BOOL)writeToFile:(NSString *)n ofType:(NSString *)t { return [[self dataOfType:t error:NULL] writeToFile:n atomically:YES]; }
@end

static char closes_key;
@implementation NSWindowController (NSWindowControllerDocuments)
- (BOOL)shouldCloseDocument { return objc_getAssociatedObject(self, &closes_key) != nil; }
- (void)setShouldCloseDocument:(BOOL)y { objc_setAssociatedObject(self, &closes_key, y ? self : nil, OBJC_ASSOCIATION_ASSIGN); }
- (NSString *)windowTitleForDocumentDisplayName:(NSString *)n { return n; }
- (void)synchronizeWindowTitleWithDocumentName {
  NSDocument *d = [self document];
  if (![self isWindowLoaded] || ![d isKindOfClass:[NSDocument class]]) return;
  [[self window] setTitle:[self windowTitleForDocumentDisplayName:[d displayName]]];
  [[self window] setRepresentedURL:[d fileURL]];
}
- (void)setDocumentEdited:(BOOL)y { if ([self isWindowLoaded]) [[self window] setDocumentEdited:y]; }
@end
