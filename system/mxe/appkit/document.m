// Documents that can be read and written as one block of data.
#import <AppKit/AppKit.h>

@implementation NSDocument {
    NSInteger _changes;
    NSMutableArray *_controllers;
}

- (id)init {
    if ((self = [super init])) {
        self.hasUndoManager = YES;
        _controllers = [[NSMutableArray alloc] init];
        [[NSNotificationCenter defaultCenter] addObserver:self selector:@selector(_windowClosing:)
            name:NSWindowWillCloseNotification object:nil];
    }
    return self;
}
- (id)initWithType:(NSString *)type error:(NSError **)error {
    if ((self = [self init])) self.fileType = type;
    return self;
}
- (id)initWithContentsOfURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error {
    if (!(self = [self initWithType:type error:error])) return nil;
    self.fileURL = url;
    if (![self readFromURL:url ofType:type error:error]) {
        [self release];
        return nil;
    }
    [_undoManager removeAllActions];
    [self updateChangeCount:NSChangeCleared];
    return self;
}
- (void)dealloc {
    [[NSNotificationCenter defaultCenter] removeObserver:self];
    [_undoManager removeAllActionsWithTarget:self];
    [_undoManager release];
    for (NSWindowController *controller in _controllers) controller.document = nil;
    [_controllers release];
    [_fileURL release];
    [_fileType release];
    [super dealloc];
}
- (NSString *)displayName { return [_fileURL lastPathComponent] ?: @"Untitled"; }
- (BOOL)readFromURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error {
    NSData *data = [NSData dataWithContentsOfURL:url options:0 error:error];
    return data && [self readFromData:data ofType:type error:error];
}
- (BOOL)writeToURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error {
    NSData *data = [self dataOfType:type error:error];
    return data && [data writeToURL:url options:NSDataWritingAtomic error:error];
}
- (BOOL)readFromData:(NSData *)data ofType:(NSString *)type error:(NSError **)error {
    if (error) *error = [NSError errorWithDomain:NSCocoaErrorDomain code:256 userInfo:nil];
    return NO;
}
- (NSData *)dataOfType:(NSString *)type error:(NSError **)error {
    if (error) *error = [NSError errorWithDomain:NSCocoaErrorDomain code:512 userInfo:nil];
    return nil;
}

- (BOOL)hasUndoManager { return _undoManager != nil; }
- (void)setHasUndoManager:(BOOL)enabled {
    if (enabled != [self hasUndoManager]) self.undoManager = enabled ? [[[NSUndoManager alloc] init] autorelease] : nil;
}
- (void)setUndoManager:(NSUndoManager *)manager {
    if (_undoManager == manager) return;
    NSNotificationCenter *center = [NSNotificationCenter defaultCenter];
    if (_undoManager) {
        [center removeObserver:self name:NSUndoManagerDidCloseUndoGroupNotification object:_undoManager];
        [_undoManager removeAllActionsWithTarget:self];
        [_undoManager release];
    }
    _undoManager = [manager retain];
    if (manager) [center addObserver:self selector:@selector(_groupClosed:)
                               name:NSUndoManagerDidCloseUndoGroupNotification object:manager];
}
- (void)_groupClosed:(NSNotification *)note {
    if ([_undoManager groupingLevel]) return;
    [self updateChangeCount:[_undoManager isUndoing] ? NSChangeUndone :
        [_undoManager isRedoing] ? NSChangeRedone : NSChangeDone];
}
- (BOOL)isDocumentEdited { return _changes != 0; }
- (void)updateChangeCount:(NSDocumentChangeType)change {
    switch (change) {
        case NSChangeDone: case NSChangeRedone: ++_changes; break;
        case NSChangeUndone: --_changes; break;
        case NSChangeCleared: case NSChangeReadOtherContents: _changes = 0; break;
        case NSChangeAutosaved: break;
    }
}
- (NSArray *)windowControllers { return [[_controllers copy] autorelease]; }
- (void)makeWindowControllers { }
- (void)addWindowController:(NSWindowController *)controller {
    if ([_controllers indexOfObjectIdenticalTo:controller] != NSNotFound) return;
    [_controllers addObject:controller];
    controller.document = self;
}
- (void)removeWindowController:(NSWindowController *)controller {
    if (controller.document == self) controller.document = nil;
    [_controllers removeObjectIdenticalTo:controller];
}
- (void)showWindows {
    for (NSWindowController *controller in [self windowControllers]) [controller showWindow:self];
}
- (void)_windowClosing:(NSNotification *)note {
    NSWindowController *controller = [[note object] windowController];
    if (controller.document != self) return;
    [self removeWindowController:controller];
    if (![_controllers count]) [self close];
}
- (BOOL)canCloseDocument {
    if (![self isDocumentEdited]) return YES;
    NSAlert *alert = [[[NSAlert alloc] init] autorelease];
    alert.messageText = [NSString stringWithFormat:@"Save changes to “%@” before closing?", [self displayName]];
    [alert addButtonWithTitle:@"Save"];
    [alert addButtonWithTitle:@"Cancel"];
    [alert addButtonWithTitle:@"Don’t Save"];
    NSModalResponse response = [alert runModal];
    if (response == NSAlertThirdButtonReturn) return YES;
    if (response != NSAlertFirstButtonReturn) return NO;
    NSURL *url = [self fileURL];
    if (!url) {
        NSSavePanel *panel = [NSSavePanel savePanel];
        if ([panel runModal] != NSModalResponseOK) return NO;
        url = panel.URL;
    }
    NSError *error = nil;
    if (!url || ![self writeToURL:url ofType:[self fileType] error:&error]) {
        if (error) [[NSAlert alertWithError:error] runModal];
        return NO;
    }
    self.fileURL = url;
    [self updateChangeCount:NSChangeCleared];
    return YES;
}
- (void)close {
    for (NSWindowController *controller in [self windowControllers]) {
        [self removeWindowController:controller];
        [controller close];
    }
    [_undoManager removeAllActionsWithTarget:self];
    [[NSDocumentController sharedDocumentController] removeDocument:self];
}
@end
