// NSFileManager, folders by their purpose, and properties of files.
#include <dlfcn.h>
#import "../private.h"
#import <Foundation/NSFiles.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <pwd.h>
#include <stdio.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>

NSFileAttributeKey const NSFileType = @"NSFileType", NSFileSize = @"NSFileSize", NSFileModificationDate = @"NSFileModificationDate", NSFileReferenceCount = @"NSFileReferenceCount", NSFileDeviceIdentifier = @"NSFileDeviceIdentifier", NSFileOwnerAccountName = @"NSFileOwnerAccountName",
    NSFileGroupOwnerAccountName = @"NSFileGroupOwnerAccountName", NSFilePosixPermissions = @"NSFilePosixPermissions", NSFileSystemNumber = @"NSFileSystemNumber", NSFileSystemFileNumber = @"NSFileSystemFileNumber", NSFileExtensionHidden = @"NSFileExtensionHidden",
    NSFileHFSCreatorCode = @"NSFileHFSCreatorCode", NSFileHFSTypeCode = @"NSFileHFSTypeCode", NSFileImmutable = @"NSFileImmutable", NSFileAppendOnly = @"NSFileAppendOnly", NSFileCreationDate = @"NSFileCreationDate", NSFileOwnerAccountID = @"NSFileOwnerAccountID",
    NSFileGroupOwnerAccountID = @"NSFileGroupOwnerAccountID", NSFileBusy = @"NSFileBusy", NSFileSystemSize = @"NSFileSystemSize", NSFileSystemFreeSize = @"NSFileSystemFreeSize", NSFileSystemNodes = @"NSFileSystemNodes", NSFileSystemFreeNodes = @"NSFileSystemFreeNodes";
NSFileAttributeType const NSFileTypeDirectory = @"NSFileTypeDirectory", NSFileTypeRegular = @"NSFileTypeRegular", NSFileTypeSymbolicLink = @"NSFileTypeSymbolicLink", NSFileTypeSocket = @"NSFileTypeSocket", NSFileTypeCharacterSpecial = @"NSFileTypeCharacterSpecial",
    NSFileTypeBlockSpecial = @"NSFileTypeBlockSpecial", NSFileTypeUnknown = @"NSFileTypeUnknown";
#define KEY(name) NSURLResourceKey const NSURL##name = @"NSURL" #name;
KEY(NameKey) KEY(LocalizedNameKey) KEY(IsRegularFileKey) KEY(IsDirectoryKey) KEY(IsSymbolicLinkKey) KEY(IsAliasFileKey) KEY(IsVolumeKey) KEY(IsPackageKey) KEY(IsApplicationKey) KEY(IsHiddenKey) KEY(IsReadableKey) KEY(IsWritableKey) KEY(IsExecutableKey) KEY(CreationDateKey) KEY(ContentAccessDateKey)
KEY(ContentModificationDateKey) KEY(AttributeModificationDateKey) KEY(LinkCountKey) KEY(TypeIdentifierKey) KEY(ContentTypeKey) KEY(FileSizeKey) KEY(TotalFileSizeKey) KEY(FileAllocatedSizeKey) KEY(TotalFileAllocatedSizeKey) KEY(FileResourceTypeKey) KEY(IsExcludedFromBackupKey)
KEY(QuarantinePropertiesKey) KEY(VolumeTotalCapacityKey) KEY(VolumeAvailableCapacityKey) KEY(VolumeAvailableCapacityForImportantUsageKey) KEY(VolumeAvailableCapacityForOpportunisticUsageKey) KEY(VolumeNameKey) KEY(VolumeIsReadOnlyKey)
NSURLResourceKey const NSURLParentDirectoryURLKey = @"NSURLParentDirectoryURLKey", NSURLVolumeURLKey = @"NSURLVolumeURLKey", NSURLPathKey = @"_NSURLPathKey";
#define TYPE(name) NSURLFileResourceType const NSURLFileResourceType##name = @"NSURLFileResourceType" #name;
TYPE(Regular) TYPE(Directory) TYPE(SymbolicLink) TYPE(NamedPipe) TYPE(CharacterSpecial) TYPE(BlockSpecial) TYPE(Socket) TYPE(Unknown)

NSError *_MXEFileError(int e, BOOL writing, NSString *path) {
  NSInteger code = writing ? (e == ENOENT ? 4 : e == EACCES || e == EPERM ? 513 : e == ENOSPC ? 640 : e == EROFS ? 642 : e == EEXIST ? 516 : 512) : (e == ENOENT || e == ENOTDIR ? 260 : e == EACCES || e == EPERM ? 257 : 256);
  return [NSError errorWithDomain:NSCocoaErrorDomain code:code userInfo:[NSDictionary dictionaryWithObjectsAndKeys:[NSError errorWithDomain:NSPOSIXErrorDomain code:e userInfo:nil], NSUnderlyingErrorKey, path, NSFilePathErrorKey, nil]];
}
static BOOL result(int r, BOOL writing, NSString *p, NSError **e) { if (!r) return YES; if (e) *e = _MXEFileError(errno, writing, p); return NO; }
#define PATH(p) ([p length] ? [p fileSystemRepresentation] : "")
static NSDate *date(struct timespec t) { return [NSDate dateWithTimeIntervalSince1970:(double)t.tv_sec + (double)t.tv_nsec * 1e-9]; }
static NSNumber *flag(BOOL b) { return [NSNumber numberWithBool:b]; }
static NSNumber *big(unsigned long long n) { return [NSNumber numberWithUnsignedLongLong:n]; }

// ---- Folders by their purpose

NSString *NSOpenStepRootDirectory(void) { return @"/"; }
NSArray *NSSearchPathForDirectoriesInDomains(NSSearchPathDirectory d, NSSearchPathDomainMask m, BOOL expand) {
  static const struct { NSSearchPathDirectory d; const char *user, *local, *system; } list[] = {
    {NSApplicationDirectory, "Applications", "/Applications", "/System/Applications"}, {NSDemoApplicationDirectory, "Applications/Demos", "/Applications/Demos", NULL}, {NSDeveloperApplicationDirectory, "Developer/Applications", "/Developer/Applications", NULL},
    {NSAdminApplicationDirectory, "Applications/Utilities", "/Applications/Utilities", "/System/Applications/Utilities"}, {NSLibraryDirectory, "Library", "/Library", "/System/Library"}, {NSDeveloperDirectory, "Developer", "/Developer", NULL}, {NSUserDirectory, NULL, "/Users", NULL},
    {NSDocumentationDirectory, "Library/Documentation", "/Library/Documentation", "/System/Library/Documentation"}, {NSDocumentDirectory, "Documents", NULL, NULL}, {NSCoreServiceDirectory, NULL, NULL, "/System/Library/CoreServices"}, {NSAutosavedInformationDirectory, "Library/Autosave Information", NULL, NULL},
    {NSDesktopDirectory, "Desktop", NULL, NULL}, {NSCachesDirectory, "Library/Caches", "/Library/Caches", "/System/Library/Caches"}, {NSApplicationSupportDirectory, "Library/Application Support", "/Library/Application Support", NULL}, {NSDownloadsDirectory, "Downloads", NULL, NULL},
    {NSInputMethodsDirectory, "Library/Input Methods", "/Library/Input Methods", "/System/Library/Input Methods"}, {NSMoviesDirectory, "Videos", NULL, NULL}, {NSMusicDirectory, "Music", NULL, NULL}, {NSPicturesDirectory, "Pictures", NULL, NULL},
    {NSPrinterDescriptionDirectory, NULL, NULL, "/System/Library/Printers/PPDs"}, {NSSharedPublicDirectory, "Public", NULL, NULL}, {NSPreferencePanesDirectory, "Library/PreferencePanes", "/Library/PreferencePanes", "/System/Library/PreferencePanes"}, {NSApplicationScriptsDirectory, "Library/Application Scripts", NULL, NULL},
    {NSAllApplicationsDirectory, "Applications", "/Applications", "/System/Applications"}, {NSAllLibrariesDirectory, "Library", "/Library", "/System/Library"}, {NSTrashDirectory, ".Trash", NULL, NULL}};
  NSMutableArray *a = [NSMutableArray array];
  for (size_t i = 0; i < sizeof list / sizeof *list; i++) if (list[i].d == d) {
    if (list[i].user && m & NSUserDomainMask) {
      NSString *p = [expand ? NSHomeDirectory() : @"~" stringByAppendingPathComponent:[NSString stringWithUTF8String:list[i].user]];
      // Every home of a Mac has these. Programs save there without looking.
      if (expand && (d == NSDesktopDirectory || d == NSDocumentDirectory || d == NSDownloadsDirectory || d == NSMoviesDirectory || d == NSMusicDirectory || d == NSPicturesDirectory)) mkdir(PATH(p), 0700);
      [a addObject:p];
    }
    if (list[i].local && m & NSLocalDomainMask) [a addObject:[NSString stringWithUTF8String:list[i].local]];
    if (list[i].system && m & NSSystemDomainMask) [a addObject:[NSString stringWithUTF8String:list[i].system]];
  }
  return a;
}

// ---- Walking through folders

static int names(NSString *p, NSMutableArray *a) {
  DIR *d = opendir(PATH(p)); if (!d) return -1;
  for (struct dirent *e; (e = readdir(d));) if (strcmp(e->d_name, ".") && strcmp(e->d_name, "..")) { NSString *s = [NSString stringWithUTF8String:e->d_name]; if (s) [a addObject:s]; }
  closedir(d); return 0;
}
static BOOL is_package(NSString *p) { static NSSet *all; static dispatch_once_t once; dispatch_once(&once, ^{ all = [[NSSet alloc] initWithObjects:@"app", @"bundle", @"framework", @"plugin", @"kext", @"rtfd", @"xpc", @"component", @"prefPane", @"photoslibrary", nil]; }); return [all containsObject:[p pathExtension]]; }
PRIVATE @interface MXEWalk : NSDirectoryEnumerator { @public NSString *_root; NSURL *_url; NSMutableArray *_open; NSString *_now; NSUInteger _options, _level; BOOL (^_handler)(NSURL *, NSError *); BOOL _enter, _done; }
@end
@implementation NSDirectoryEnumerator
- (NSDictionary *)fileAttributes { return nil; }
- (NSDictionary *)directoryAttributes { return nil; }
- (NSUInteger)level { return 0; }
- (BOOL)isEnumeratingDirectoryPostOrder { return NO; }
- (void)skipDescendents {}
- (void)skipDescendants { [self skipDescendents]; }
@end
@implementation MXEWalk
- (id)initWithPath:(NSString *)p url:(NSURL *)u options:(NSUInteger)o handler:(BOOL (^)(NSURL *, NSError *))h {
  if ((self = [super init])) { _root = [p copy]; _url = [u retain]; _options = o; _handler = [h copy]; _open = [[NSMutableArray alloc] init]; [self _enter:@""]; }
  return self;
}
- (void)dealloc { [_root release]; [_url release]; [_open release]; [_now release]; [_handler release]; [super dealloc]; }
- (NSString *)_full:(NSString *)p { return [p length] ? [_root stringByAppendingPathComponent:p] : _root; }
// The folders on the way: each has its path and the names that are left.
- (void)_enter:(NSString *)p {
  NSMutableArray *a = [NSMutableArray array];
  if (names([self _full:p], a)) { if (_handler && !_handler([NSURL fileURLWithPath:[self _full:p]], _MXEFileError(errno, NO, [self _full:p]))) _done = YES; return; }
  [_open addObject:[NSArray arrayWithObjects:p, [a objectEnumerator], nil]];
}
- (id)nextObject {
  if (_enter) { _enter = NO; [self _enter:_now]; }
  while (!_done && [_open count]) {
    NSArray *top = [_open lastObject]; NSString *n = [[top objectAtIndex:1] nextObject];
    if (!n) { [_open removeLastObject]; continue; }
    if (_options & NSDirectoryEnumerationSkipsHiddenFiles && [n hasPrefix:@"."]) continue;
    [_now release]; _now = [[[top objectAtIndex:0] stringByAppendingPathComponent:n] copy]; _level = [_open count];
    struct stat s; BOOL folder = !lstat(PATH([self _full:_now]), &s) && S_ISDIR(s.st_mode);
    _enter = folder && !(_options & NSDirectoryEnumerationSkipsSubdirectoryDescendants) && !(_options & NSDirectoryEnumerationSkipsPackageDescendants && is_package(n));
    return _url ? (id)[NSURL fileURLWithPath:[self _full:_now] isDirectory:folder] : _now;
  }
  return nil;
}
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s objects:(id *)b count:(NSUInteger)n { static unsigned long same; id o = [self nextObject]; if (!o || !n) return 0; s->state = 1; s->mutationsPtr = &same; b[0] = o; s->itemsPtr = b; return 1; }
- (NSUInteger)level { return _level; }
- (void)skipDescendents { _enter = NO; }
- (NSDictionary *)fileAttributes { return _now ? [[NSFileManager defaultManager] attributesOfItemAtPath:[self _full:_now] error:NULL] : nil; }
- (NSDictionary *)directoryAttributes { return [[NSFileManager defaultManager] attributesOfItemAtPath:_root error:NULL]; }
@end

// ---- NSFileManager

static NSString *type(mode_t m) { return S_ISREG(m) ? NSFileTypeRegular : S_ISDIR(m) ? NSFileTypeDirectory : S_ISLNK(m) ? NSFileTypeSymbolicLink : S_ISSOCK(m) ? NSFileTypeSocket : S_ISCHR(m) ? NSFileTypeCharacterSpecial : S_ISBLK(m) ? NSFileTypeBlockSpecial : NSFileTypeUnknown; }
static int copy_file(const char *a, const char *b, const struct stat *s) {
  int in = open(a, O_RDONLY | O_CLOEXEC), out = -1, bad = 0; if (in < 0) return -1;
  if ((out = open(b, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, s->st_mode & 0777)) < 0) { bad = errno; close(in); errno = bad; return -1; }
  char *buffer = malloc(1 << 20);
  for (ssize_t n; !bad && (n = read(in, buffer, 1 << 20));) { if (n < 0) { if (errno != EINTR) bad = errno; continue; } for (ssize_t k = 0, w; k < n; k += w) if ((w = write(out, buffer + k, (size_t)(n - k))) < 0) { if (errno == EINTR) { w = 0; continue; } bad = errno; break; } }
  free(buffer); fchmod(out, s->st_mode & 07777); struct timeval t[2] = {{s->st_atimespec.tv_sec, (int)(s->st_atimespec.tv_nsec / 1000)}, {s->st_mtimespec.tv_sec, (int)(s->st_mtimespec.tv_nsec / 1000)}};
  if (close(out) && !bad) bad = errno;
  close(in); if (!bad) utimes(b, t); else { unlink(b); errno = bad; }
  return bad ? -1 : 0;
}
static int copy_all(NSString *a, NSString *b) {
  struct stat s; if (lstat(PATH(a), &s)) return -1;
  if (S_ISLNK(s.st_mode)) { char to[1025]; ssize_t n = readlink(PATH(a), to, 1024); if (n < 0) return -1; to[n] = 0; return symlink(to, PATH(b)); }
  if (!S_ISDIR(s.st_mode)) return copy_file(PATH(a), PATH(b), &s);
  if (mkdir(PATH(b), (s.st_mode & 0777) | 0700)) return -1;
  NSMutableArray *n = [NSMutableArray array]; if (names(a, n)) return -1;
  for (NSString *x in n) @autoreleasepool { if (copy_all([a stringByAppendingPathComponent:x], [b stringByAppendingPathComponent:x])) return -1; }
  return chmod(PATH(b), s.st_mode & 07777);
}
static int remove_all(NSString *p) {
  struct stat s; if (lstat(PATH(p), &s)) return -1;
  if (!S_ISDIR(s.st_mode)) return unlink(PATH(p));
  NSMutableArray *n = [NSMutableArray array]; if (names(p, n)) return -1;
  for (NSString *x in n) @autoreleasepool { if (remove_all([p stringByAppendingPathComponent:x])) return -1; }
  return rmdir(PATH(p));
}
// Whether a folder would be put into itself.
static BOOL within(NSString *b, NSString *a) { char x[1025], y[1025]; if (!realpath(PATH(a), x) || !realpath(PATH([b stringByDeletingLastPathComponent]), y)) return NO; size_t n = strlen(x); return !strncmp(x, y, n) && (!y[n] || y[n] == '/'); }
@implementation NSFileManager
+ (NSFileManager *)defaultManager { static id m; static dispatch_once_t once; dispatch_once(&once, ^{ m = [[NSFileManager alloc] init]; }); return m; }
- (id)delegate { return _delegate; }
- (void)setDelegate:(id)d { _delegate = d; }
- (NSString *)currentDirectoryPath { char b[1025]; return getcwd(b, sizeof b) ? [self stringWithFileSystemRepresentation:b length:strlen(b)] : nil; }
- (BOOL)changeCurrentDirectoryPath:(NSString *)p { return !chdir(PATH(p)); }
- (NSURL *)homeDirectoryForCurrentUser { return [NSURL fileURLWithPath:NSHomeDirectory() isDirectory:YES]; }
- (NSURL *)homeDirectoryForUser:(NSString *)u { NSString *p = NSHomeDirectoryForUser(u); return p ? [NSURL fileURLWithPath:p isDirectory:YES] : nil; }
- (NSURL *)temporaryDirectory { return [NSURL fileURLWithPath:NSTemporaryDirectory() isDirectory:YES]; }
- (BOOL)fileExistsAtPath:(NSString *)p { return [self fileExistsAtPath:p isDirectory:NULL]; }
- (BOOL)fileExistsAtPath:(NSString *)p isDirectory:(BOOL *)d { struct stat s; if (stat(PATH(p), &s)) return NO; if (d) *d = S_ISDIR(s.st_mode); return YES; }
- (BOOL)isReadableFileAtPath:(NSString *)p { return !access(PATH(p), R_OK); }
- (BOOL)isWritableFileAtPath:(NSString *)p { return !access(PATH(p), W_OK); }
- (BOOL)isExecutableFileAtPath:(NSString *)p { return !access(PATH(p), X_OK); }
- (BOOL)isDeletableFileAtPath:(NSString *)p { return [p length] && !access(PATH([p stringByDeletingLastPathComponent]), W_OK); }
- (BOOL)contentsEqualAtPath:(NSString *)a andPath:(NSString *)b {
  struct stat s, t; if (lstat(PATH(a), &s) || lstat(PATH(b), &t) || (s.st_mode & S_IFMT) != (t.st_mode & S_IFMT)) return NO;
  if (S_ISLNK(s.st_mode)) return [[self destinationOfSymbolicLinkAtPath:a error:NULL] isEqual:[self destinationOfSymbolicLinkAtPath:b error:NULL]];
  if (!S_ISDIR(s.st_mode)) return s.st_size == t.st_size && [[self contentsAtPath:a] isEqual:[self contentsAtPath:b]];
  NSArray *x = [self contentsOfDirectoryAtPath:a error:NULL], *y = [self contentsOfDirectoryAtPath:b error:NULL]; if (![[NSSet setWithArray:x] isEqual:[NSSet setWithArray:y]]) return NO;
  for (NSString *n in x) if (![self contentsEqualAtPath:[a stringByAppendingPathComponent:n] andPath:[b stringByAppendingPathComponent:n]]) return NO;
  return YES;
}
- (NSString *)displayNameAtPath:(NSString *)p { NSString *n = [p lastPathComponent]; return [[n pathExtension] isEqualToString:@"app"] ? [n stringByDeletingPathExtension] : n; }
- (NSArray *)componentsToDisplayForPath:(NSString *)p { NSMutableArray *a = [NSMutableArray array]; for (NSString *c in [p pathComponents]) [a addObject:[self displayNameAtPath:c]]; return a; }
- (NSData *)contentsAtPath:(NSString *)p { return [NSData dataWithContentsOfFile:p]; }
- (BOOL)createFileAtPath:(NSString *)p contents:(NSData *)d attributes:(NSDictionary *)a { return [d ? d : [NSData data] writeToFile:p atomically:YES] && (!a || [self setAttributes:a ofItemAtPath:p error:NULL]); }
- (const char *)fileSystemRepresentationWithPath:(NSString *)p { return [p fileSystemRepresentation]; }
- (NSString *)stringWithFileSystemRepresentation:(const char *)s length:(NSUInteger)n { return [[[NSString alloc] initWithBytes:s length:n encoding:NSUTF8StringEncoding] autorelease]; }
- (NSDictionary *)attributesOfItemAtPath:(NSString *)p error:(NSError **)e {
  struct stat s; if (!result(lstat(PATH(p), &s), NO, p, e)) return nil;
  NSMutableDictionary *d = [NSMutableDictionary dictionaryWithObjectsAndKeys:type(s.st_mode), NSFileType, big((unsigned long long)s.st_size), NSFileSize, date(s.st_mtimespec), NSFileModificationDate, date(s.st_birthtimespec), NSFileCreationDate, big(s.st_nlink), NSFileReferenceCount,
    big(s.st_mode & 07777), NSFilePosixPermissions, big((unsigned long long)s.st_dev), NSFileSystemNumber, big(s.st_ino), NSFileSystemFileNumber, big(s.st_uid), NSFileOwnerAccountID, big(s.st_gid), NSFileGroupOwnerAccountID, flag(NO), NSFileExtensionHidden, nil];
  struct passwd *u = getpwuid(s.st_uid); if (u && u->pw_name) [d setObject:[NSString stringWithUTF8String:u->pw_name] forKey:NSFileOwnerAccountName];
  struct group *g = getgrgid(s.st_gid); if (g && g->gr_name) [d setObject:[NSString stringWithUTF8String:g->gr_name] forKey:NSFileGroupOwnerAccountName];
  if (S_ISCHR(s.st_mode) || S_ISBLK(s.st_mode)) [d setObject:big((unsigned long long)s.st_rdev) forKey:NSFileDeviceIdentifier];
  return d;
}
- (NSDictionary *)attributesOfFileSystemForPath:(NSString *)p error:(NSError **)e {
  struct statfs s; if (!result(statfs(PATH(p), &s), NO, p, e)) return nil;
  return [NSDictionary dictionaryWithObjectsAndKeys:big(s.f_blocks * s.f_bsize), NSFileSystemSize, big(s.f_bavail * s.f_bsize), NSFileSystemFreeSize, big(s.f_files), NSFileSystemNodes, big(s.f_ffree), NSFileSystemFreeNodes, big((unsigned)s.f_fsid.val[0]), NSFileSystemNumber, nil];
}
- (BOOL)setAttributes:(NSDictionary *)a ofItemAtPath:(NSString *)p error:(NSError **)e {
  NSNumber *mode = [a objectForKey:NSFilePosixPermissions], *u = [a objectForKey:NSFileOwnerAccountID], *g = [a objectForKey:NSFileGroupOwnerAccountID]; NSDate *t = [a objectForKey:NSFileModificationDate];
  if (mode && !result(chmod(PATH(p), (mode_t)[mode unsignedIntValue]), YES, p, e)) return NO;
  if ((u || g) && !result(chown(PATH(p), u ? [u unsignedIntValue] : (uid_t)-1, g ? [g unsignedIntValue] : (gid_t)-1), YES, p, e)) return NO;
  if (t) { double x = [t timeIntervalSince1970]; long s = (long)floor(x); struct timeval v[2] = {{s, (int)((x - (double)s) * 1e6)}, {s, (int)((x - (double)s) * 1e6)}}; if (!result(utimes(PATH(p), v), YES, p, e)) return NO; }
  return YES;
}
- (NSArray *)contentsOfDirectoryAtPath:(NSString *)p error:(NSError **)e { NSMutableArray *a = [NSMutableArray array]; return result(names(p, a), NO, p, e) ? a : nil; }
- (NSArray *)directoryContentsAtPath:(NSString *)p { return [self contentsOfDirectoryAtPath:p error:NULL]; }
- (NSArray *)subpathsOfDirectoryAtPath:(NSString *)p error:(NSError **)e { DIR *d = opendir(PATH(p)); if (!result(d ? 0 : -1, NO, p, e)) return nil; closedir(d); return [[self enumeratorAtPath:p] allObjects]; }
- (NSArray *)subpathsAtPath:(NSString *)p { return [self subpathsOfDirectoryAtPath:p error:NULL]; }
- (NSArray *)contentsOfDirectoryAtURL:(NSURL *)u includingPropertiesForKeys:(NSArray *)k options:(NSDirectoryEnumerationOptions)o error:(NSError **)e {
  DIR *d = opendir(PATH([u path])); if (!result(d ? 0 : -1, NO, [u path], e)) return nil; closedir(d);
  return [[self enumeratorAtURL:u includingPropertiesForKeys:k options:o | NSDirectoryEnumerationSkipsSubdirectoryDescendants errorHandler:nil] allObjects];
}
- (NSDirectoryEnumerator *)enumeratorAtPath:(NSString *)p { struct stat s; return stat(PATH(p), &s) || !S_ISDIR(s.st_mode) ? nil : [[[MXEWalk alloc] initWithPath:p url:nil options:0 handler:nil] autorelease]; }
- (NSDirectoryEnumerator *)enumeratorAtURL:(NSURL *)u includingPropertiesForKeys:(NSArray *)k options:(NSDirectoryEnumerationOptions)o errorHandler:(BOOL (^)(NSURL *, NSError *))h { return [u path] ? [[[MXEWalk alloc] initWithPath:[u path] url:u options:o handler:h] autorelease] : nil; }
- (NSArray *)mountedVolumeURLsIncludingResourceValuesForKeys:(NSArray *)k options:(NSVolumeEnumerationOptions)o { NSMutableArray *a = [NSMutableArray arrayWithObject:[NSURL fileURLWithPath:@"/" isDirectory:YES]]; for (NSString *n in [self contentsOfDirectoryAtPath:@"/Volumes" error:NULL]) [a addObject:[NSURL fileURLWithPath:[@"/Volumes" stringByAppendingPathComponent:n] isDirectory:YES]]; return a; }
- (BOOL)createDirectoryAtPath:(NSString *)p withIntermediateDirectories:(BOOL)all attributes:(NSDictionary *)a error:(NSError **)e {
  if (![p length]) { errno = ENOENT; return result(-1, YES, p, e); }
  if (mkdir(PATH(p), 0777)) {
    BOOL folder = NO; int why = errno; NSString *up = [p stringByDeletingLastPathComponent];
    if (all && why == EEXIST && [self fileExistsAtPath:p isDirectory:&folder] && folder) return YES;
    errno = why; if (!all || why != ENOENT || ![up length] || [up isEqualToString:p]) return result(-1, YES, p, e);
    if (![self createDirectoryAtPath:up withIntermediateDirectories:YES attributes:a error:e]) return NO;
    if (mkdir(PATH(p), 0777) && errno != EEXIST) return result(-1, YES, p, e);
  }
  return !a || [self setAttributes:a ofItemAtPath:p error:e];
}
- (BOOL)createDirectoryAtURL:(NSURL *)u withIntermediateDirectories:(BOOL)all attributes:(NSDictionary *)a error:(NSError **)e { return [self createDirectoryAtPath:[u path] withIntermediateDirectories:all attributes:a error:e]; }
- (BOOL)createSymbolicLinkAtPath:(NSString *)p withDestinationPath:(NSString *)to error:(NSError **)e { return result(symlink(PATH(to), PATH(p)), YES, p, e); }
- (BOOL)createSymbolicLinkAtURL:(NSURL *)u withDestinationURL:(NSURL *)to error:(NSError **)e { return [self createSymbolicLinkAtPath:[u path] withDestinationPath:[to path] error:e]; }
- (NSString *)destinationOfSymbolicLinkAtPath:(NSString *)p error:(NSError **)e { char b[1025]; ssize_t n = readlink(PATH(p), b, 1024); return result(n < 0 ? -1 : 0, NO, p, e) ? [self stringWithFileSystemRepresentation:b length:(NSUInteger)n] : nil; }
static BOOL is_free(NSString *b, NSError **e) { struct stat s; if (lstat(PATH(b), &s)) return YES; errno = EEXIST; return result(-1, YES, b, e); }
- (BOOL)copyItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError **)e { struct stat s; if (!result(lstat(PATH(a), &s), NO, a, e) || !is_free(b, e)) return NO; if (S_ISDIR(s.st_mode) && within(b, a)) { errno = EINVAL; return result(-1, YES, b, e); } return result(copy_all(a, b), YES, b, e); }
- (BOOL)moveItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError **)e {
  struct stat s, t; if (!result(lstat(PATH(a), &s), YES, a, e)) return NO;
  // A name may change only in its capital letters.
  if (!lstat(PATH(b), &t) && (s.st_ino != t.st_ino || s.st_dev != t.st_dev || [a isEqualToString:b])) { errno = EEXIST; return result(-1, YES, b, e); }
  if (!rename(PATH(a), PATH(b))) return YES;
  if (errno != EXDEV) return result(-1, YES, b, e);
  if (copy_all(a, b)) { int why = errno; remove_all(b); errno = why; return result(-1, YES, b, e); }
  return result(remove_all(a), YES, a, e);
}
- (BOOL)linkItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError **)e { return result(link(PATH(a), PATH(b)), YES, b, e); }
- (BOOL)removeItemAtPath:(NSString *)p error:(NSError **)e { return result(remove_all(p), YES, p, e); }
- (BOOL)copyItemAtURL:(NSURL *)a toURL:(NSURL *)b error:(NSError **)e { return [self copyItemAtPath:[a path] toPath:[b path] error:e]; }
- (BOOL)moveItemAtURL:(NSURL *)a toURL:(NSURL *)b error:(NSError **)e { return [self moveItemAtPath:[a path] toPath:[b path] error:e]; }
- (BOOL)linkItemAtURL:(NSURL *)a toURL:(NSURL *)b error:(NSError **)e { return [self linkItemAtPath:[a path] toPath:[b path] error:e]; }
- (BOOL)removeItemAtURL:(NSURL *)u error:(NSError **)e { return [self removeItemAtPath:[u path] error:e]; }
- (BOOL)trashItemAtURL:(NSURL *)u resultingItemURL:(NSURL **)to error:(NSError **)e {
  NSString *bin = [NSHomeDirectory() stringByAppendingPathComponent:@".Trash"], *n = [u lastPathComponent], *p = [bin stringByAppendingPathComponent:n]; struct stat s;
  if (![self createDirectoryAtPath:bin withIntermediateDirectories:YES attributes:[NSDictionary dictionaryWithObject:[NSNumber numberWithInt:0700] forKey:NSFilePosixPermissions] error:e]) return NO;
  for (int i = 2; !lstat(PATH(p), &s); i++) { NSString *x = [n pathExtension]; p = [bin stringByAppendingPathComponent:[x length] ? [NSString stringWithFormat:@"%@ %d.%@", [n stringByDeletingPathExtension], i, x] : [NSString stringWithFormat:@"%@ %d", n, i]]; }
  if (![self moveItemAtPath:[u path] toPath:p error:e]) return NO;
  if (to) *to = [NSURL fileURLWithPath:p];
  return YES;
}
- (BOOL)replaceItemAtURL:(NSURL *)u withItemAtURL:(NSURL *)n backupItemName:(NSString *)b options:(NSFileManagerItemReplacementOptions)o resultingItemURL:(NSURL **)to error:(NSError **)e {
  NSString *old = [u path], *new = [n path], *aside = [[old stringByDeletingLastPathComponent] stringByAppendingPathComponent:b ? b : [NSString stringWithFormat:@".%@.%@", [old lastPathComponent], [[NSProcessInfo processInfo] globallyUniqueString]]];
  struct stat s; BOOL had = !lstat(PATH(old), &s); if (had && ![self moveItemAtPath:old toPath:aside error:e]) return NO;
  if (![self moveItemAtPath:new toPath:old error:e]) { if (had) rename(PATH(aside), PATH(old)); return NO; }
  if (had && !(b && o & NSFileManagerItemReplacementWithoutDeletingBackupItem)) remove_all(aside);
  if (to) *to = u;
  return YES;
}
- (NSArray *)URLsForDirectory:(NSSearchPathDirectory)d inDomains:(NSSearchPathDomainMask)m { NSMutableArray *a = [NSMutableArray array]; for (NSString *p in NSSearchPathForDirectoriesInDomains(d, m, YES)) [a addObject:[NSURL fileURLWithPath:p isDirectory:YES]]; return a; }
- (NSURL *)URLForDirectory:(NSSearchPathDirectory)d inDomain:(NSSearchPathDomainMask)m appropriateForURL:(NSURL *)u create:(BOOL)c error:(NSError **)e {
  if (d == NSItemReplacementDirectory) { char t[1025]; snprintf(t, sizeof t, "%s/.replace-XXXXXX", u ? PATH([[u path] stringByDeletingLastPathComponent]) : PATH(NSTemporaryDirectory())); return result(mkdtemp(t) ? 0 : -1, YES, [u path], e) ? [NSURL fileURLWithPath:[NSString stringWithUTF8String:t] isDirectory:YES] : nil; }
  NSURL *f = [[self URLsForDirectory:d inDomains:m] firstObject]; if (!f) { errno = ENOENT; result(-1, NO, nil, e); return nil; }
  return !c || [self createDirectoryAtURL:f withIntermediateDirectories:YES attributes:nil error:e] ? f : nil;
}
@end
@implementation NSDictionary (NSFileAttributes)
- (unsigned long long)fileSize { return [[self objectForKey:NSFileSize] unsignedLongLongValue]; }
- (NSDate *)fileModificationDate { return [self objectForKey:NSFileModificationDate]; }
- (NSDate *)fileCreationDate { return [self objectForKey:NSFileCreationDate]; }
- (NSString *)fileType { return [self objectForKey:NSFileType]; }
- (NSString *)fileOwnerAccountName { return [self objectForKey:NSFileOwnerAccountName]; }
- (NSString *)fileGroupOwnerAccountName { return [self objectForKey:NSFileGroupOwnerAccountName]; }
- (NSUInteger)filePosixPermissions { return [[self objectForKey:NSFilePosixPermissions] unsignedIntegerValue]; }
- (NSUInteger)fileSystemFileNumber { return [[self objectForKey:NSFileSystemFileNumber] unsignedIntegerValue]; }
- (NSInteger)fileSystemNumber { return [[self objectForKey:NSFileSystemNumber] integerValue]; }
@end

// ---- Properties of a URL. Nothing is remembered: each call asks the file.

// The kind of a file as UniformTypeIdentifiers knows it, which lies above this library.
@interface NSObject (MXETypes) + (id)typeWithIdentifier:(NSString *)n; + (id)typeWithFilenameExtension:(NSString *)x; - (NSString *)identifier; @end
static id type_of(NSString *name, mode_t m) {
  Class c = NSClassFromString(@"UTType");
  if (!c && dlopen("/System/Library/Frameworks/UniformTypeIdentifiers.framework/UniformTypeIdentifiers", RTLD_LAZY)) c = NSClassFromString(@"UTType");
  const BOOL folder = S_ISDIR(m), whole = folder && is_package(name);
  id t = S_ISLNK(m) || (folder && !whole) ? nil : [c typeWithFilenameExtension:[name pathExtension]];
  return t ? t : [c typeWithIdentifier:S_ISLNK(m) ? @"public.symlink" : whole ? @"com.apple.package" : folder ? @"public.folder" : @"public.data"];
}
static id property(NSURL *u, NSString *k, const struct stat *s) {
  NSString *p = [u path], *n = [p lastPathComponent]; mode_t m = s->st_mode;
#define IS(name) [k isEqualToString:NSURL##name]
  if (IS(NameKey)) return n;
  if (IS(LocalizedNameKey)) return [[NSFileManager defaultManager] displayNameAtPath:p];
  if (IS(IsRegularFileKey)) return flag(S_ISREG(m));
  if (IS(IsDirectoryKey)) return flag(S_ISDIR(m));
  // A link of the Finder would be a file with bookmark data. Those are not made here.
  if (IS(IsAliasFileKey)) return flag(S_ISLNK(m));
  if (IS(IsSymbolicLinkKey)) return flag(S_ISLNK(m));
  if (IS(IsPackageKey)) return flag(S_ISDIR(m) && is_package(n));
  if (IS(IsApplicationKey)) return flag(S_ISDIR(m) && [[n pathExtension] isEqualToString:@"app"]);
  if (IS(IsHiddenKey)) return flag([n hasPrefix:@"."]);
  if (IS(IsReadableKey)) return flag(!access(PATH(p), R_OK));
  if (IS(IsWritableKey)) return flag(!access(PATH(p), W_OK));
  if (IS(IsExecutableKey)) return flag(!access(PATH(p), X_OK));
  if (IS(CreationDateKey)) return date(s->st_birthtimespec);
  if (IS(ContentAccessDateKey)) return date(s->st_atimespec);
  if (IS(ContentModificationDateKey)) return date(s->st_mtimespec);
  if (IS(AttributeModificationDateKey)) return date(s->st_ctimespec);
  if (IS(LinkCountKey)) return big(s->st_nlink);
  if (IS(PathKey)) return p;
  if (IS(ContentTypeKey)) return type_of(n, m);
  if (IS(TypeIdentifierKey)) return [type_of(n, m) identifier];
  if (IS(ParentDirectoryURLKey)) return [p isEqualToString:@"/"] ? nil : [u URLByDeletingLastPathComponent];
  if (IS(FileSizeKey) || IS(TotalFileSizeKey)) return S_ISDIR(m) ? nil : big((unsigned long long)s->st_size);
  if (IS(FileAllocatedSizeKey) || IS(TotalFileAllocatedSizeKey)) return S_ISDIR(m) ? nil : big((unsigned long long)s->st_blocks * 512);
  if (IS(FileResourceTypeKey)) return S_ISREG(m) ? NSURLFileResourceTypeRegular : S_ISDIR(m) ? NSURLFileResourceTypeDirectory : S_ISLNK(m) ? NSURLFileResourceTypeSymbolicLink : S_ISFIFO(m) ? NSURLFileResourceTypeNamedPipe : S_ISSOCK(m) ? NSURLFileResourceTypeSocket : S_ISCHR(m) ? NSURLFileResourceTypeCharacterSpecial : S_ISBLK(m) ? NSURLFileResourceTypeBlockSpecial : NSURLFileResourceTypeUnknown;
  if ([k isEqual:@"NSURLHasHiddenExtensionKey"]) return flag(NO); // the desktop shows names whole
  if ([k isEqual:@"NSURLEffectiveIconKey"]) return [[NSClassFromString(@"NSWorkspace") performSelector:@selector(sharedWorkspace)] performSelector:@selector(iconForFile:) withObject:p];
  if (IS(IsExcludedFromBackupKey) || [k isEqual:@"NSURLIsAliasFileKey"]) return flag(NO);
  if ([k hasPrefix:@"NSURLVolume"] || IS(IsVolumeKey)) {
    struct statfs f; if (statfs(PATH(p), &f)) return nil;
    if (IS(IsVolumeKey)) return flag(!strcmp(f.f_mntonname, PATH(p)));
    if (IS(VolumeURLKey)) return [NSURL fileURLWithPath:[NSString stringWithUTF8String:f.f_mntonname] isDirectory:YES];
    if (IS(VolumeNameKey)) return [[NSString stringWithUTF8String:f.f_mntonname] lastPathComponent];
    if (IS(VolumeTotalCapacityKey)) return big(f.f_blocks * f.f_bsize);
    if (IS(VolumeAvailableCapacityKey) || IS(VolumeAvailableCapacityForImportantUsageKey) || IS(VolumeAvailableCapacityForOpportunisticUsageKey)) return big(f.f_bavail * f.f_bsize);
    if ([k isEqual:@"NSURLVolumeLocalizedNameKey"]) return !strcmp(f.f_mntonname, "/") ? @"anyOS" : [[NSString stringWithUTF8String:f.f_mntonname] lastPathComponent];
    if ([k isEqual:@"NSURLVolumeSupportsCaseSensitiveNamesKey"] || [k isEqual:@"NSURLVolumeIsLocalKey"] || [k isEqual:@"NSURLVolumeIsBrowsableKey"] || [k isEqual:@"NSURLVolumeIsInternalKey"]) return flag(YES);
    if ([k isEqual:@"NSURLVolumeIsRemovableKey"] || [k isEqual:@"NSURLVolumeIsEjectableKey"]) return flag(NO);
    if (IS(VolumeIsReadOnlyKey)) return flag(f.f_flags & MNT_RDONLY);
  }
  return nil;
}
@implementation NSURL (NSURLResources)
- (BOOL)getResourceValue:(id *)v forKey:(NSString *)k error:(NSError **)e { struct stat s; if (v) *v = nil; if (!result(lstat(PATH([self path]), &s), NO, [self path], e)) return NO; if (v) *v = property(self, k, &s); return YES; }
- (NSDictionary *)resourceValuesForKeys:(NSArray *)keys error:(NSError **)e { struct stat s; if (!result(lstat(PATH([self path]), &s), NO, [self path], e)) return nil; NSMutableDictionary *d = [NSMutableDictionary dictionary]; for (NSString *k in keys) { id v = property(self, k, &s); if (v) [d setObject:v forKey:k]; } return d; }
- (BOOL)setResourceValue:(id)v forKey:(NSString *)k error:(NSError **)e {
  struct stat s; NSString *p = [self path]; if (!result(lstat(PATH(p), &s), YES, p, e)) return NO;
  if (IS(ContentModificationDateKey)) return [[NSFileManager defaultManager] setAttributes:[NSDictionary dictionaryWithObject:v forKey:NSFileModificationDate] ofItemAtPath:p error:e];
  if (IS(NameKey)) return [[NSFileManager defaultManager] moveItemAtPath:p toPath:[[p stringByDeletingLastPathComponent] stringByAppendingPathComponent:v] error:e];
  return YES;
}
- (BOOL)setResourceValues:(NSDictionary *)d error:(NSError **)e { for (NSString *k in d) if (![self setResourceValue:[d objectForKey:k] forKey:k error:e]) return NO; return YES; }
- (void)removeCachedResourceValueForKey:(NSString *)k {}
- (void)removeAllCachedResourceValues {}
@end
