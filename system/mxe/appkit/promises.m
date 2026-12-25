// Files that a program promises in a drag and writes only when they are taken.
#import "view.h"

NAMED(NSFilePromiseItemType, "com.apple.NSFilePromiseItemMetaData")

@implementation NSFilePromiseProvider { NSString *_type; __weak id _delegate; id _info; }
- (id)initWithFileType:(NSString *)t delegate:(id)d { if ((self = [super init])) { _type = [t copy]; _delegate = d; } return self; }
- (void)dealloc { [_type release]; [_info release]; [super dealloc]; }
- (NSString *)fileType { return _type; }
- (void)setFileType:(NSString *)t { [_type autorelease]; _type = [t copy]; }
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d { _delegate = d; }
- (id)userInfo { return _info; }
- (void)setUserInfo:(id)i { [_info autorelease]; _info = [i retain]; }
- (NSArray *)writableTypesForPasteboard:(NSPasteboard *)p { return [NSArray arrayWithObjects:NSFilePromiseItemType, NSPasteboardTypeFileURL, nil]; }
- (NSUInteger)writingOptionsForType:(NSString *)t pasteboard:(NSPasteboard *)p { return 1 << 9; } // promised

// Whoever asks for the file gets one in a folder of its own.
- (NSURL *)_write {
    NSString *name = [[_delegate filePromiseProvider:self fileNameForType:_type] lastPathComponent];
    if (![name length] || [name hasPrefix:@".."]) return nil;
    NSString *folder = [NSTemporaryDirectory() stringByAppendingPathComponent:[[NSUUID UUID] UUIDString]];
    if (![[NSFileManager defaultManager] createDirectoryAtPath:folder withIntermediateDirectories:YES attributes:nil error:NULL]) return nil;
    NSURL *u = [NSURL fileURLWithPath:[folder stringByAppendingPathComponent:name]];
    __block BOOL ended = NO, good = NO;
    [_delegate filePromiseProvider:self writePromiseToURL:u completionHandler:^(NSError *e) { good = !e; ended = YES; }];
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:60];
    while (!ended && [limit timeIntervalSinceNow] > 0) [[NSRunLoop currentRunLoop] runMode:NSModalPanelRunLoopMode beforeDate:[NSDate dateWithTimeIntervalSinceNow:.05]];
    return good ? u : nil;
}
- (id)pasteboardPropertyListForType:(NSString *)t { return [t isEqual:NSPasteboardTypeFileURL] ? [[self _write] absoluteString] : _type; }
@end

// Other programs of anyOS hand over files, never promises.
@implementation NSFilePromiseReceiver
+ (NSArray *)readableDraggedTypes { return [NSArray arrayWithObject:NSFilePromiseItemType]; }
- (NSArray *)fileTypes { return [NSArray array]; }
- (NSArray *)fileNames { return [NSArray array]; }
- (void)receivePromisedFilesAtDestination:(NSURL *)u options:(NSDictionary *)o operationQueue:(NSOperationQueue *)q reader:(void (^)(NSURL *, NSError *))b {}
@end
