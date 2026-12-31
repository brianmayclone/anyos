// New, Open and the like: what the shared controller of a program does with
// the document types in its Info.plist.
#import "document.h"

static NSArray *types(void) { NSArray *a = [[NSBundle mainBundle] objectForInfoDictionaryKey:@"CFBundleDocumentTypes"]; return [a isKindOfClass:[NSArray class]] ? a : [NSArray array]; }
static NSDictionary *type_named(NSString *n) { for (NSDictionary *t in types()) if ([[t objectForKey:@"CFBundleTypeName"] isEqual:n] || [[t objectForKey:@"LSItemContentTypes"] containsObject:n]) return t; return nil; }
static NSError *cannot(NSInteger code, NSURL *u) { return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:u ? [NSDictionary dictionaryWithObject:u forKey:NSURLErrorKey] : nil]; }
enum { READ_UNKNOWN = 256 };

@implementation NSDocumentController (NSDocumentFiles)
- (NSString *)defaultType {
  for (NSDictionary *t in types()) if ([[t objectForKey:@"CFBundleTypeRole"] isEqual:@"Editor"] && [t objectForKey:@"NSDocumentClass"]) return [t objectForKey:@"CFBundleTypeName"];
  return nil;
}
- (Class)documentClassForType:(NSString *)t { NSString *c = [type_named(t) objectForKey:@"NSDocumentClass"]; return c ? NSClassFromString(c) : Nil; }
- (NSArray *)documentClassNames {
  NSMutableArray *a = [NSMutableArray array];
  for (NSDictionary *t in types()) { NSString *c = [t objectForKey:@"NSDocumentClass"]; if (c && ![a containsObject:c]) [a addObject:c]; }
  return a;
}
- (NSString *)displayNameForType:(NSString *)t { NSString *n = [type_named(t) objectForKey:@"CFBundleTypeName"]; return n ? n : t; }
- (NSArray *)fileExtensionsFromType:(NSString *)t { NSArray *a = [type_named(t) objectForKey:@"CFBundleTypeExtensions"]; return a ? a : [NSArray array]; }
- (NSString *)typeFromFileExtension:(NSString *)x {
  NSString *any = nil;
  for (NSDictionary *t in types()) for (NSString *k in [t objectForKey:@"CFBundleTypeExtensions"]) {
    if (x && [k caseInsensitiveCompare:x] == NSOrderedSame) return [t objectForKey:@"CFBundleTypeName"];
    if (!any && [k isEqual:@"*"]) any = [t objectForKey:@"CFBundleTypeName"];
  }
  return any;
}
- (NSString *)typeForContentsOfURL:(NSURL *)u error:(NSError **)e {
  NSString *t = [self typeFromFileExtension:[u pathExtension]];
  // Any file may be a plain text, for a program that has such a type.
  static NSString *const texts[] = {@"public.plain-text", @"public.text", @"public.data"};
  for (int i = 0; i < 3 && !t; i++) for (NSDictionary *d in types()) if ([[d objectForKey:@"LSItemContentTypes"] containsObject:texts[i]]) { t = [d objectForKey:@"CFBundleTypeName"]; break; }
  if (!t) t = [self defaultType];
  if (!t && e) *e = cannot(READ_UNKNOWN, u);
  return t;
}

- (NSDocument *)documentForWindow:(NSWindow *)w { id d = [[w windowController] document]; return [d isKindOfClass:[NSDocument class]] ? d : nil; }
- (NSDocument *)documentForFileName:(NSString *)n { return n ? [self documentForURL:[NSURL fileURLWithPath:n]] : nil; }
- (NSDocument *)currentDocument { NSDocument *d = [self documentForWindow:[NSApp keyWindow]]; return d ? d : [self documentForWindow:[NSApp mainWindow]]; }
- (NSString *)currentDirectory { NSURL *u = [[self currentDocument] fileURL]; return u ? [[u path] stringByDeletingLastPathComponent] : nil; }
- (BOOL)hasEditedDocuments { for (NSDocument *d in [self documents]) if ([d isDocumentEdited]) return YES; return NO; }
- (NSUInteger)maximumRecentDocumentCount { return 10; }
- (void)noteNewRecentDocument:(NSDocument *)d { if ([d fileURL]) [self noteNewRecentDocumentURL:[d fileURL]]; }

// ---- Making and opening
- (NSDocument *)makeUntitledDocumentOfType:(NSString *)t error:(NSError **)e {
  Class c = [self documentClassForType:t];
  NSDocument *d = [[[c alloc] initWithType:t error:e] autorelease];
  if (!d && e && !*e) *e = cannot(READ_UNKNOWN, nil);
  return d;
}
- (NSDocument *)makeDocumentWithContentsOfURL:(NSURL *)u ofType:(NSString *)t error:(NSError **)e {
  Class c = [self documentClassForType:t];
  NSDocument *d = [[[c alloc] initWithContentsOfURL:u ofType:t error:e] autorelease];
  if (!d && e && !*e) *e = cannot(READ_UNKNOWN, u);
  return d;
}
- (id)_untitled:(NSString *)t show:(BOOL)show error:(NSError **)e {
  static NSUInteger count;
  NSDocument *d = [self makeUntitledDocumentOfType:t error:e];
  if (!d) return nil;
  d->_untitled = ++count;
  [self addDocument:d];
  if (show) { [d makeWindowControllers]; [d showWindows]; }
  return d;
}
- (NSDocument *)openUntitledDocumentAndDisplay:(BOOL)show error:(NSError **)e { return [self _untitled:[self defaultType] show:show error:e]; }
- (id)openUntitledDocumentOfType:(NSString *)t display:(BOOL)show { return [self _untitled:t show:show error:NULL]; }
- (id)openDocumentWithContentsOfURL:(NSURL *)u display:(BOOL)show error:(NSError **)e {
  NSDocument *d = [self documentForURL:u];
  if (!d) {
    NSString *t = [self typeForContentsOfURL:u error:e];
    d = t ? [self makeDocumentWithContentsOfURL:u ofType:t error:e] : nil;
    if (!d) return nil;
    [self addDocument:d];
  }
  // It may have been opened without a window before.
  if (show) { if (![d.windowControllers count]) [d makeWindowControllers]; [d showWindows]; }
  [self noteNewRecentDocument:d];
  return d;
}
- (void)openDocumentWithContentsOfURL:(NSURL *)u display:(BOOL)show completionHandler:(void (^)(NSDocument *, BOOL, NSError *))done {
  NSError *e = nil;
  const BOOL open = [self documentForURL:u] != nil;
  NSDocument *d = [self openDocumentWithContentsOfURL:u display:show error:&e];
  if (done) done(d, d && open, d ? nil : e ? e : cannot(READ_UNKNOWN, u));
}
- (id)openDocumentWithContentsOfFile:(NSString *)n display:(BOOL)show { return n ? [self openDocumentWithContentsOfURL:[NSURL fileURLWithPath:n] display:show error:NULL] : nil; }

// ---- The menu
- (void)newDocument:(id)s { NSError *e = nil; if (![self openUntitledDocumentAndDisplay:YES error:&e]) [self presentError:e ? e : cannot(READ_UNKNOWN, nil)]; }
- (NSInteger)runModalOpenPanel:(NSOpenPanel *)p forTypes:(NSArray *)t { [p setAllowedFileTypes:t]; return [p runModal]; }
- (NSArray *)URLsFromRunningOpenPanel {
  NSOpenPanel *p = [NSOpenPanel openPanel];
  NSMutableArray *x = [NSMutableArray array];
  BOOL all = NO;
  for (NSDictionary *t in types()) {
    if (![t objectForKey:@"NSDocumentClass"]) continue;
    NSArray *a = [t objectForKey:@"CFBundleTypeExtensions"];
    if (![a count] || [a containsObject:@"*"]) all = YES;
    for (NSString *k in a) if (![x containsObject:k]) [x addObject:k];
  }
  [p setAllowsMultipleSelection:YES];
  if ([self currentDirectory]) [p setDirectoryURL:[NSURL fileURLWithPath:[self currentDirectory]]];
  return [self runModalOpenPanel:p forTypes:all ? nil : x] == NSModalResponseOK ? [p URLs] : nil;
}
- (void)openDocument:(id)s { for (NSURL *u in [self URLsFromRunningOpenPanel]) { NSError *e = nil; if (![self openDocumentWithContentsOfURL:u display:YES error:&e] && e) [self presentError:e]; } }
- (void)saveAllDocuments:(id)s { for (NSDocument *d in [self documents]) if ([d isDocumentEdited]) [d saveDocument:s]; }
- (void)closeAllDocumentsWithDelegate:(id)o didCloseAllSelector:(SEL)s contextInfo:(void *)x {
  BOOL all = YES;
  for (NSDocument *d in [self documents]) { if (![d _mayClose]) { all = NO; break; } [d close]; }
  if (o && s) ((void (*)(id, SEL, id, BOOL, void *))objc_msgSend)(o, s, self, all, x);
}
- (NSError *)willPresentError:(NSError *)e { return e; }
- (BOOL)presentError:(NSError *)e { return [NSApp presentError:[self willPresentError:e]]; }
- (BOOL)validateUserInterfaceItem:(id)i { const SEL a = [i action]; return a == @selector(newDocument:) ? [self defaultType] != nil : a == @selector(saveAllDocuments:) ? [self hasEditedDocuments] : a == @selector(clearRecentDocuments:) ? [[self recentDocumentURLs] count] != 0 : YES; }
- (BOOL)validateMenuItem:(NSMenuItem *)i { return [self validateUserInterfaceItem:i]; }

// ---- For the application
- (BOOL)_mayQuit { for (NSDocument *d in [self documents]) if (![d _mayClose]) return NO; return YES; }
// Without files a program starts with a new document, unless it shows a window already.
- (BOOL)_openPaths:(NSArray *)files {
  if (!files) {
    for (NSWindow *w in [NSApp windows]) if ([w isVisible]) return NO;
    return [self defaultType] && [self openUntitledDocumentAndDisplay:YES error:NULL];
  }
  for (NSString *f in files) { NSError *e = nil; if (![self openDocumentWithContentsOfURL:[NSURL fileURLWithPath:f] display:YES error:&e] && e) [self presentError:e]; }
  return YES;
}
@end
