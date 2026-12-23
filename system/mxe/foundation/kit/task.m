// NSFileHandle, NSPipe and NSTask.
#import "../private.h"
#import <Foundation/NSFiles.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
PRIVATE NSError *_MXEFileError(int e, BOOL writing, NSString *path);

NSNotificationName const NSFileHandleReadCompletionNotification = @"NSFileHandleReadCompletionNotification", NSFileHandleReadToEndOfFileCompletionNotification = @"NSFileHandleReadToEndOfFileCompletionNotification", NSFileHandleConnectionAcceptedNotification = @"NSFileHandleConnectionAcceptedNotification",
    NSFileHandleDataAvailableNotification = @"NSFileHandleDataAvailableNotification", NSTaskDidTerminateNotification = @"NSTaskDidTerminateNotification";
NSString *const NSFileHandleNotificationDataItem = @"NSFileHandleNotificationDataItem", *const NSFileHandleNotificationFileHandleItem = @"NSFileHandleNotificationFileHandleItem";

@implementation NSFileHandle
static id standard(int f) { static id all[3]; static dispatch_once_t once; dispatch_once(&once, ^{ for (int i = 0; i < 3; i++) all[i] = [[NSFileHandle alloc] initWithFileDescriptor:i closeOnDealloc:NO]; }); return all[f]; }
+ (NSFileHandle *)fileHandleWithStandardInput { return standard(0); }
+ (NSFileHandle *)fileHandleWithStandardOutput { return standard(1); }
+ (NSFileHandle *)fileHandleWithStandardError { return standard(2); }
+ (NSFileHandle *)fileHandleWithNullDevice { return [self _open:@"/dev/null" flags:O_RDWR error:NULL]; }
+ (id)_open:(NSString *)p flags:(int)f error:(NSError **)e { int d = [p length] ? open([p fileSystemRepresentation], f | O_CLOEXEC) : (errno = ENOENT, -1); if (d < 0) { if (e) *e = _MXEFileError(errno, f != O_RDONLY, p); return nil; } return [[[self alloc] initWithFileDescriptor:d closeOnDealloc:YES] autorelease]; }
+ (id)fileHandleForReadingAtPath:(NSString *)p { return [self _open:p flags:O_RDONLY error:NULL]; }
+ (id)fileHandleForWritingAtPath:(NSString *)p { return [self _open:p flags:O_WRONLY error:NULL]; }
+ (id)fileHandleForUpdatingAtPath:(NSString *)p { return [self _open:p flags:O_RDWR error:NULL]; }
+ (id)fileHandleForReadingFromURL:(NSURL *)u error:(NSError **)e { return [self _open:[u path] flags:O_RDONLY error:e]; }
+ (id)fileHandleForWritingToURL:(NSURL *)u error:(NSError **)e { return [self _open:[u path] flags:O_WRONLY error:e]; }
+ (id)fileHandleForUpdatingURL:(NSURL *)u error:(NSError **)e { return [self _open:[u path] flags:O_RDWR error:e]; }
- (id)init { return [self initWithFileDescriptor:-1 closeOnDealloc:NO]; }
- (id)initWithFileDescriptor:(int)f { return [self initWithFileDescriptor:f closeOnDealloc:NO]; }
- (id)initWithFileDescriptor:(int)f closeOnDealloc:(BOOL)c { if ((self = [super init])) { _file = f; _owned = c; } return self; }
- (void)dealloc { [self setReadabilityHandler:nil]; [self setWriteabilityHandler:nil]; if (_owned && _file >= 0) close(_file); [super dealloc]; }
- (int)fileDescriptor { return _file; }
static void bad(id self, SEL s, NSError *e) { _MXERaise(NSFileHandleOperationException, @"*** -[NSFileHandle %s]: %@", sel_getName(s), [[[e userInfo] objectForKey:NSUnderlyingErrorKey] localizedDescription]); }
- (NSData *)_read:(NSUInteger)n once:(BOOL)once error:(NSError **)e {
  NSMutableData *d = [NSMutableData data]; char *b = malloc(65536);
  while ([d length] < n) {
    ssize_t r = read(_file, b, MIN(n - [d length], 65536)); if (r < 0 && errno == EINTR) continue;
    if (r < 0) { if (e) *e = _MXEFileError(errno, NO, nil); d = nil; break; }
    if (!r) break;
    [d appendBytes:b length:(NSUInteger)r]; if (once) break;
  }
  free(b); return d;
}
- (NSData *)readDataToEndOfFileAndReturnError:(NSError **)e { return [self _read:NSUIntegerMax once:NO error:e]; }
- (NSData *)readDataUpToLength:(NSUInteger)n error:(NSError **)e { return [self _read:n once:NO error:e]; }
#define READ(n, one) NSError *e = nil; NSData *d = [self _read:n once:one error:&e]; if (!d) bad(self, _cmd, e); return d
- (NSData *)readDataToEndOfFile { READ(NSUIntegerMax, NO); }
- (NSData *)readDataOfLength:(NSUInteger)n { READ(n, NO); }
- (NSData *)availableData { struct stat s; BOOL plain = !fstat(_file, &s) && S_ISREG(s.st_mode); READ(plain ? NSUIntegerMax : 65536, !plain); }
- (BOOL)writeData:(NSData *)d error:(NSError **)e {
  const char *p = [d bytes]; NSUInteger n = [d length];
  while (n) { ssize_t w = write(_file, p, n); if (w < 0) { if (errno == EINTR) continue; if (e) *e = _MXEFileError(errno, YES, nil); return NO; } p += w; n -= (NSUInteger)w; }
  return YES;
}
- (void)writeData:(NSData *)d { NSError *e = nil; if (![self writeData:d error:&e]) bad(self, _cmd, e); }
- (unsigned long long)_seek:(off_t)o from:(int)w { off_t r = lseek(_file, o, w); if (r < 0) bad(self, @selector(seekToFileOffset:), _MXEFileError(errno, NO, nil)); return (unsigned long long)r; }
- (unsigned long long)offsetInFile { return [self _seek:0 from:SEEK_CUR]; }
- (unsigned long long)seekToEndOfFile { return [self _seek:0 from:SEEK_END]; }
- (void)seekToFileOffset:(unsigned long long)o { [self _seek:(off_t)o from:SEEK_SET]; }
- (void)truncateFileAtOffset:(unsigned long long)o { if (ftruncate(_file, (off_t)o)) bad(self, _cmd, _MXEFileError(errno, YES, nil)); [self seekToFileOffset:o]; }
- (void)synchronizeFile { fsync(_file); }
- (BOOL)closeAndReturnError:(NSError **)e { [self setReadabilityHandler:nil]; [self setWriteabilityHandler:nil]; int f = _file; _file = -1; if (f >= 0 && close(f)) { if (e) *e = _MXEFileError(errno, YES, nil); return NO; } return YES; }
- (void)closeFile { [self closeAndReturnError:NULL]; }
- (id)_source:(dispatch_source_type_t)t handler:(void (^)(NSFileHandle *))h {
  __block NSFileHandle *me = self; dispatch_source_t s = dispatch_source_create(t, (uintptr_t)_file, 0, dispatch_get_global_queue(0, 0));
  dispatch_source_set_event_handler(s, ^{ @autoreleasepool { h(me); } }); dispatch_resume(s); return (id)s;
}
static void cancel(id *s) { if (!*s) return; dispatch_source_cancel((dispatch_source_t)*s); dispatch_release((dispatch_source_t)*s); *s = nil; }
- (void (^)(NSFileHandle *))readabilityHandler { return _reader; }
- (void)setReadabilityHandler:(void (^)(NSFileHandle *))h { cancel(&_read_source); h = [h copy]; [_reader autorelease]; _reader = h; if (h && _file >= 0) _read_source = [self _source:DISPATCH_SOURCE_TYPE_READ handler:h]; }
- (void (^)(NSFileHandle *))writeabilityHandler { return _writer; }
- (void)setWriteabilityHandler:(void (^)(NSFileHandle *))h { cancel(&_write_source); h = [h copy]; [_writer autorelease]; _writer = h; if (h && _file >= 0) _write_source = [self _source:DISPATCH_SOURCE_TYPE_WRITE handler:h]; }
// The result is reported in the run loop of the thread that asked.
- (void)_later:(NSString *)name do:(NSData *(^)(void))b {
  CFRunLoopRef l = (CFRunLoopRef)CFRetain(CFRunLoopGetCurrent()); CFRunLoopSourceContext c = {0}; CFRunLoopSourceRef keep = CFRunLoopSourceCreate(DEFAULT, 0, &c); CFRunLoopAddSource(l, keep, kCFRunLoopCommonModes);
  [NSThread detachNewThreadWithBlock:^{
    NSData *d = [b() retain];
    CFRunLoopPerformBlock(l, kCFRunLoopCommonModes, ^{
      CFRunLoopRemoveSource(l, keep, kCFRunLoopCommonModes);
      [[NSNotificationCenter defaultCenter] postNotificationName:name object:self userInfo:d ? [NSDictionary dictionaryWithObject:d forKey:NSFileHandleNotificationDataItem] : nil]; [d release]; CFRelease(keep);
    });
    CFRunLoopWakeUp(l); CFRelease(l);
  }];
}
- (void)readInBackgroundAndNotify { [self _later:NSFileHandleReadCompletionNotification do:^{ NSData *d = [self _read:65536 once:YES error:NULL]; return d ? d : [NSData data]; }]; }
- (void)readToEndOfFileInBackgroundAndNotify { [self _later:NSFileHandleReadToEndOfFileCompletionNotification do:^{ NSData *d = [self _read:NSUIntegerMax once:NO error:NULL]; return d ? d : [NSData data]; }]; }
- (void)waitForDataInBackgroundAndNotify { [self _later:NSFileHandleDataAvailableNotification do:^NSData *{ fd_set f; FD_ZERO(&f); if (_file >= 0 && _file < FD_SETSIZE) { FD_SET(_file, &f); select(_file + 1, &f, NULL, NULL, NULL); } return nil; }]; }
@end

@implementation NSPipe
+ (NSPipe *)pipe { return [[[self alloc] init] autorelease]; }
- (id)init {
  if (!(self = [super init])) return nil;
  int f[2]; if (pipe(f)) { [self release]; return nil; }
  for (int i = 0; i < 2; i++) fcntl(f[i], F_SETFD, FD_CLOEXEC);
  _read = [[NSFileHandle alloc] initWithFileDescriptor:f[0] closeOnDealloc:YES]; _write = [[NSFileHandle alloc] initWithFileDescriptor:f[1] closeOnDealloc:YES]; return self;
}
- (void)dealloc { [_read release]; [_write release]; [super dealloc]; }
- (NSFileHandle *)fileHandleForReading { return _read; }
- (NSFileHandle *)fileHandleForWriting { return _write; }
@end

@implementation NSTask
+ (NSTask *)launchedTaskWithLaunchPath:(NSString *)p arguments:(NSArray *)a { NSTask *t = [[[self alloc] init] autorelease]; [t setLaunchPath:p]; [t setArguments:a]; [t launch]; return t; }
+ (NSTask *)launchedTaskWithExecutableURL:(NSURL *)u arguments:(NSArray *)a error:(NSError **)e terminationHandler:(void (^)(NSTask *))h { NSTask *t = [[[self alloc] init] autorelease]; [t setExecutableURL:u]; [t setArguments:a]; [t setTerminationHandler:h]; return [t launchAndReturnError:e] ? t : nil; }
- (id)init { if ((self = [super init])) { _state = [[NSCondition alloc] init]; _quality = NSQualityOfServiceDefault; } return self; }
- (void)dealloc { [_path release]; [_folder release]; [_arguments release]; [_environment release]; [_input release]; [_output release]; [_errors release]; [_handler release]; [_state release]; [super dealloc]; }
#define COPIED(type, get, set, field) - (type)get { return field; } - (void)set:(type)v { v = [v copy]; [field release]; field = v; }
#define KEPT(get, set, field) - (id)get { return field; } - (void)set:(id)v { [v retain]; [field release]; field = v; }
COPIED(NSString *, launchPath, setLaunchPath, _path) COPIED(NSString *, currentDirectoryPath, setCurrentDirectoryPath, _folder) COPIED(NSArray *, arguments, setArguments, _arguments) COPIED(NSDictionary *, environment, setEnvironment, _environment)
KEPT(standardInput, setStandardInput, _input) KEPT(standardOutput, setStandardOutput, _output) KEPT(standardError, setStandardError, _errors)
- (void (^)(NSTask *))terminationHandler { return _handler; }
- (void)setTerminationHandler:(void (^)(NSTask *))h { h = [h copy]; [_state lock]; id old = _handler; _handler = h; [_state unlock]; [old release]; }
- (NSURL *)executableURL { return _path ? [NSURL fileURLWithPath:_path] : nil; }
- (void)setExecutableURL:(NSURL *)u { [self setLaunchPath:[u path]]; }
- (NSURL *)currentDirectoryURL { return _folder ? [NSURL fileURLWithPath:_folder isDirectory:YES] : nil; }
- (void)setCurrentDirectoryURL:(NSURL *)u { [self setCurrentDirectoryPath:[u path]]; }
- (NSQualityOfService)qualityOfService { return _quality; }
- (void)setQualityOfService:(NSQualityOfService)q { _quality = q; }
static char **list(NSArray *a) { char **v = calloc([a count] + 1, sizeof(char *)); NSUInteger i = 0; for (NSString *s in a) v[i++] = strdup([[s description] UTF8String]); return v; }
static void drop(char **v) { for (char **p = v; p && *p; p++) free(*p); free(v); }
- (void)_ended:(int)status {
  [_state lock]; _status = status; _ended = YES; void (^h)(NSTask *) = [_handler retain]; [_state broadcast]; [_state unlock];
  if (h) { h(self); [h release]; } else [[NSNotificationCenter defaultCenter] performSelectorOnMainThread:@selector(postNotification:) withObject:[NSNotification notificationWithName:NSTaskDidTerminateNotification object:self] waitUntilDone:NO];
}
- (BOOL)launchAndReturnError:(NSError **)e {
  if (_started) _MXERaise(NSInvalidArgumentException, @"*** -[NSTask launch]: task already launched");
  if (![_path length]) _MXERaise(NSInvalidArgumentException, @"*** -[NSTask launch]: launch path not set");
  struct stat s; int why = stat([_path fileSystemRepresentation], &s) ? errno : S_ISDIR(s.st_mode) || access([_path fileSystemRepresentation], X_OK) ? EACCES : 0;
  if (!why) {
    posix_spawn_file_actions_t actions; posix_spawn_file_actions_init(&actions); posix_spawnattr_t attributes; posix_spawnattr_init(&attributes); posix_spawnattr_setflags(&attributes, POSIX_SPAWN_CLOEXEC_DEFAULT);
    id ends[3] = {_input, _output, _errors};
    for (int i = 0; i < 3; i++) { id h = [ends[i] isKindOfClass:[NSPipe class]] ? i ? [ends[i] fileHandleForWriting] : [ends[i] fileHandleForReading] : ends[i]; int f = h ? [h fileDescriptor] : i; if (f >= 0) posix_spawn_file_actions_adddup2(&actions, f, i); }
    if (_folder) posix_spawn_file_actions_addchdir(&actions, [_folder fileSystemRepresentation]);
    NSMutableArray *env = [NSMutableArray array]; NSDictionary *all = _environment ? _environment : [[NSProcessInfo processInfo] environment]; for (NSString *k in all) [env addObject:[NSString stringWithFormat:@"%@=%@", k, [all objectForKey:k]]];
    char **argv = list([[NSArray arrayWithObject:_path] arrayByAddingObjectsFromArray:_arguments ? _arguments : [NSArray array]]), **envp = list(env);
    why = posix_spawn(&_pid, [_path fileSystemRepresentation], &actions, &attributes, argv, envp); drop(argv); drop(envp); posix_spawn_file_actions_destroy(&actions); posix_spawnattr_destroy(&attributes);
  }
  if (why) { if (e) *e = _MXEFileError(why, NO, _path); return NO; }
  _started = YES;
  // The child has the other ends now. Readers see the end when it is gone.
  if ([_input isKindOfClass:[NSPipe class]]) [[_input fileHandleForReading] closeFile];
  if ([_output isKindOfClass:[NSPipe class]]) [[_output fileHandleForWriting] closeFile];
  if ([_errors isKindOfClass:[NSPipe class]]) [[_errors fileHandleForWriting] closeFile];
  int pid = _pid; [NSThread detachNewThreadWithBlock:^{ int st = 0; while (waitpid(pid, &st, 0) < 0 && errno == EINTR); [self _ended:st]; }];
  return YES;
}
- (void)launch { NSError *e = nil; if (![self launchAndReturnError:&e]) _MXERaise(NSInvalidArgumentException, @"%@", [e code] == 260 ? @"launch path not accessible" : [NSString stringWithFormat:@"Couldn't launch %@: %@", _path, [[[e userInfo] objectForKey:NSUnderlyingErrorKey] localizedDescription]]); }
- (void)_signal:(int)s { [_state lock]; if (_started && !_ended) kill(_pid, s); [_state unlock]; }
- (void)interrupt { [self _signal:SIGINT]; }
- (void)terminate { [self _signal:SIGTERM]; }
- (BOOL)suspend { [self _signal:SIGSTOP]; return YES; }
- (BOOL)resume { [self _signal:SIGCONT]; return YES; }
- (BOOL)isRunning { [_state lock]; BOOL r = _started && !_ended; [_state unlock]; return r; }
- (void)waitUntilExit {
  // On the main thread its run loop goes on.
  if ([NSThread isMainThread]) { while ([self isRunning]) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, true) == kCFRunLoopRunFinished ? (void)usleep(2000) : (void)0; return; }
  [_state lock]; while (_started && !_ended) [_state wait]; [_state unlock];
}
- (int)processIdentifier { return _pid; }
- (int)terminationStatus { if (!_ended) _MXERaise(NSInvalidArgumentException, @"*** -[NSTask terminationStatus]: task still running"); return WIFSIGNALED(_status) ? WTERMSIG(_status) : WEXITSTATUS(_status); }
- (NSTaskTerminationReason)terminationReason { if (!_ended) _MXERaise(NSInvalidArgumentException, @"*** -[NSTask terminationReason]: task still running"); return WIFSIGNALED(_status) ? NSTaskTerminationReasonUncaughtSignal : NSTaskTerminationReasonExit; }
@end
