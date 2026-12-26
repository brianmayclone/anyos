// Dialogs for files. libanyui shows them; here is only what a program asks for
// and what the user has chosen. Views a program adds are not shown.
#import "view.h"
#define VALUE(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { field = v; }
#define TEXT(get, set, field) - (NSString *)get { return field ? field : @""; } - (void)set:(NSString *)v { [field autorelease]; field = [v copy]; }

@implementation NSSavePanel { @protected NSArray *_urls, *_kinds, *_types; NSURL *_folder; NSString *_action, *_message, *_label, *_name; NSView *_extra; NSWindow *_owner; void (^_then)(NSModalResponse); BOOL _open, _other, _packages, _unseen, _files, _folders, _many, _fixed, _hides, _hidden, _tags; int _dropped; }
+ (NSSavePanel *)savePanel { return [[[NSSavePanel alloc] init] autorelease]; }
- (id)init { if ((self = [super initWithContentRect:NSMakeRect(0, 0, 640, 440) styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:YES])) { [self setReleasedWhenClosed:NO]; [self setTitle:@""]; _files = YES; } return self; }
- (void)dealloc { [_urls release]; [_kinds release]; [_types release]; [_folder release]; [_action release]; [_message release]; [_label release]; [_name release]; [_extra release]; [_owner release]; [_then release]; [super dealloc]; }
- (uint32_t)_wishes { return PICK_FILES | PICK_SAVE; }
// Extensions. Names of types are only known if a file name says as much.
- (NSArray *)_extensions {
  static NSDictionary *known; if (!known) known = [[NSDictionary alloc] initWithObjectsAndKeys:@"txt", @"public.plain-text", @"txt", @"public.utf8-plain-text", @"png", @"public.png", @"jpg,jpeg", @"public.jpeg", @"tif,tiff", @"public.tiff", @"gif", @"com.compuserve.gif", @"pdf", @"com.adobe.pdf", @"html,htm", @"public.html", @"xml", @"public.xml", @"json", @"public.json", @"rtf", @"public.rtf", @"zip", @"public.zip-archive", @"csv", @"public.comma-separated-values-text", @"app", @"com.apple.application-bundle", @"torrent", @"org.bittorrent.torrent", nil];
  NSMutableArray *a = [NSMutableArray array]; if (_other && ([self _wishes] & PICK_SAVE)) return a; for (id t in _types) if ([t respondsToSelector:@selector(preferredFilenameExtension)]) { NSString *e = [t performSelector:@selector(preferredFilenameExtension)]; if ([e length]) [a addObject:e]; else return [NSArray array]; }
  for (NSString *k in _kinds) { NSString *e = [known objectForKey:k]; if (!e && ([k hasPrefix:@"public."] || [[k componentsSeparatedByString:@"."] count] > 2)) continue; if (!e) e = [k hasPrefix:@"."] ? [k substringFromIndex:1] : k; for (NSString *x in [e componentsSeparatedByString:@","]) if ([x length] && ![a containsObject:x]) [a addObject:x]; } return a;
}
- (void)_ask {
  NSWindow *o = _owner ? _owner : [NSApp keyWindow]; NSString *title = [_message length] ? _message : [self title]; uint32_t head[2] = {o && o != self ? (uint32_t)[o windowNumber] : 0, [self _wishes] | (_unseen ? PICK_HIDDEN : 0) | (_packages ? 0 : PICK_PACKAGES)}; NSMutableArray *t = [NSMutableArray array];
  for (NSString *s in [NSArray arrayWithObjects:_folder ? [_folder path] : @"", [[self nameFieldStringValue] stringByReplacingOccurrencesOfString:@"/" withString:@":"], title, [self prompt], [[self _extensions] componentsJoinedByString:@","], nil]) [t addObject:[[s stringByReplacingOccurrencesOfString:@"\x1f" withString:@" "] stringByReplacingOccurrencesOfString:@"\n" withString:@" "]];
  NSMutableData *d = [NSMutableData dataWithBytes:head length:sizeof head]; [d appendData:[[t componentsJoinedByString:@"\x1f"] dataUsingEncoding:NSUTF8StringEncoding]]; display_send(MESSAGE_PICK, (uint32_t)_number, [d bytes], [d length]);
}
- (BOOL)isVisible { return _open; } - (void)center { } - (BOOL)canBecomeKeyWindow { return NO; } - (void)orderFrontRegardless { if (_open) return; [_urls release]; _urls = nil; _open = YES; if (display.online) [self _ask]; else [self _finish:NO]; }
- (void)makeKeyAndOrderFront:(id)s { [self orderFrontRegardless]; } - (void)orderFront:(id)s { [self orderFrontRegardless]; } - (void)orderOut:(id)s { if (_open) [self cancel:s]; } - (void)close { [self orderOut:nil]; }
- (void)cancel:(id)s { if (!_open) return; if (display.online) { _dropped++; display_words(MESSAGE_PICK, (uint32_t)_number, 2, 0, 0); } [self _finish:NO]; } - (void)ok:(id)s { }
- (void)_finish:(BOOL)y {
  if (getenv("MXE_DEBUG")) NSLog(@"MXE: the panel %p ends with %d, %s, modal is %@", self, y, _then ? "a block waits" : "a loop waits", [NSApp modalWindow]);
  _open = NO; NSModalResponse r = y ? NSModalResponseOK : NSModalResponseCancel; if (!_then) { if ([NSApp modalWindow] == self) [NSApp stopModalWithCode:r]; return; } void (^f)(NSModalResponse) = _then; _then = nil; [_owner autorelease]; _owner = nil; f(r); [f release]; [self release];
}
- (void)_picked:(NSString *)paths {
  if (getenv("MXE_DEBUG")) NSLog(@"MXE: chosen for %@: %@, open %d, dropped %d, delegate %@, kinds %@, types %@", [self class], paths, _open, _dropped, [[self delegate] class], _kinds, _types);
  if (_dropped) { _dropped--; return; } if (!_open) return; NSMutableArray *a = [NSMutableArray array]; for (NSString *p in [paths componentsSeparatedByString:@"\x1e"]) if ([p length]) [a addObject:[NSURL fileURLWithPath:p]]; id d = [self delegate];
  if ([a count] && [d respondsToSelector:@selector(panel:validateURL:error:)]) for (NSURL *u in a) { NSError *e = nil; if ([d panel:self validateURL:u error:&e]) continue; if (getenv("MXE_DEBUG")) NSLog(@"MXE: the program does not want %@: %@", u, e); if (e) [[NSAlert alertWithError:e] runModal]; if (_open) [self _ask]; return; }
  if ([a count]) { _urls = [a copy]; NSURL *u = [a objectAtIndex:0]; [self setDirectoryURL:[u URLByDeletingLastPathComponent]]; if ([self _wishes] & PICK_SAVE) [self setNameFieldStringValue:[u lastPathComponent]]; } [self _finish:[a count] != 0];
}
- (NSModalResponse)runModal { if (!display.online) return NSModalResponseCancel; NSModalResponse r = [NSApp runModalForWindow:self]; return r == NSModalResponseOK ? r : NSModalResponseCancel; }
- (void)beginSheetModalForWindow:(NSWindow *)w completionHandler:(void (^)(NSModalResponse))h { if (_open) return; [self retain]; [_then release]; _then = h ? [h copy] : [^(NSModalResponse r) { } copy]; [_owner release]; _owner = [w retain]; if (display.online) [self orderFrontRegardless]; else { _open = YES; [self performSelector:@selector(cancel:) withObject:nil afterDelay:0]; } }
- (void)beginWithCompletionHandler:(void (^)(NSModalResponse))h { [self beginSheetModalForWindow:nil completionHandler:h]; } - (void)validateVisibleColumns { }

- (NSURL *)URL { return [_urls count] ? [_urls objectAtIndex:0] : nil; } - (NSURL *)directoryURL { return _folder; } - (void)setDirectoryURL:(NSURL *)u { [_folder autorelease]; _folder = [u copy]; }
- (NSArray *)allowedFileTypes { return _kinds; } - (void)setAllowedFileTypes:(NSArray *)a { [_kinds autorelease]; _kinds = [a copy]; } - (NSArray *)allowedContentTypes { return _types ? _types : [NSArray array]; } - (void)setAllowedContentTypes:(NSArray *)a { [_types autorelease]; _types = [a copy]; }
VALUE(BOOL, allowsOtherFileTypes, setAllowsOtherFileTypes, _other) VALUE(BOOL, canSelectHiddenExtension, setCanSelectHiddenExtension, _hides) VALUE(BOOL, extensionHidden, setExtensionHidden, _hidden) VALUE(BOOL, treatsFilePackagesAsDirectories, setTreatsFilePackagesAsDirectories, _packages) VALUE(BOOL, showsHiddenFiles, setShowsHiddenFiles, _unseen) VALUE(BOOL, showsTagField, setShowsTagField, _tags)
- (BOOL)isExtensionHidden { return _hidden; } - (BOOL)canCreateDirectories { return !_fixed; } - (void)setCanCreateDirectories:(BOOL)y { _fixed = !y; } - (BOOL)isExpanded { return YES; }
TEXT(prompt, setPrompt, _action) TEXT(message, setMessage, _message) TEXT(nameFieldLabel, setNameFieldLabel, _label) TEXT(nameFieldStringValue, setNameFieldStringValue, _name) - (NSView *)accessoryView { return _extra; } - (void)setAccessoryView:(NSView *)v { [_extra autorelease]; _extra = [v retain]; }
- (NSString *)filename { return [[self URL] path]; } - (NSString *)requiredFileType { return [_kinds count] ? [_kinds objectAtIndex:0] : nil; } - (void)setRequiredFileType:(NSString *)t { [self setAllowedFileTypes:[t length] ? [NSArray arrayWithObject:t] : nil]; } - (void)setDirectory:(NSString *)d { [self setDirectoryURL:d ? [NSURL fileURLWithPath:d] : nil]; }
- (NSInteger)runModalForDirectory:(NSString *)d file:(NSString *)f { if (d) [self setDirectory:d]; if (f) [self setNameFieldStringValue:f]; return [self runModal]; }
@end

@implementation NSOpenPanel { BOOL _alias, _far, _conflicts, _shown; }
+ (NSOpenPanel *)openPanel { return [[[NSOpenPanel alloc] init] autorelease]; } - (id)init { if ((self = [super init])) _alias = YES; return self; }
- (uint32_t)_wishes { return (_files || !_folders ? PICK_FILES : 0) | (_folders ? PICK_FOLDERS : 0) | (_many ? PICK_MANY : 0); }
- (NSArray *)URLs { return _urls ? _urls : [NSArray array]; } - (NSArray *)filenames { return [[self URLs] valueForKey:@"path"]; }
VALUE(BOOL, canChooseFiles, setCanChooseFiles, _files) VALUE(BOOL, canChooseDirectories, setCanChooseDirectories, _folders) VALUE(BOOL, allowsMultipleSelection, setAllowsMultipleSelection, _many) VALUE(BOOL, resolvesAliases, setResolvesAliases, _alias) VALUE(BOOL, canDownloadUbiquitousContents, setCanDownloadUbiquitousContents, _far) VALUE(BOOL, canResolveUbiquitousConflicts, setCanResolveUbiquitousConflicts, _conflicts) VALUE(BOOL, isAccessoryViewDisclosed, setAccessoryViewDisclosed, _shown)
@end
