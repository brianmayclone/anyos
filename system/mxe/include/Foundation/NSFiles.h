/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#include <Foundation/NSKeys.h>
#include <Foundation/NSPlaces.h>
typedef NSString *NSFileAttributeKey, *NSFileAttributeType, *NSURLResourceKey, *NSURLFileResourceType;
typedef NS_ENUM(NSUInteger, NSSearchPathDirectory) { NSApplicationDirectory = 1, NSDemoApplicationDirectory, NSDeveloperApplicationDirectory, NSAdminApplicationDirectory, NSLibraryDirectory, NSDeveloperDirectory, NSUserDirectory, NSDocumentationDirectory,
  NSDocumentDirectory, NSCoreServiceDirectory, NSAutosavedInformationDirectory, NSDesktopDirectory, NSCachesDirectory, NSApplicationSupportDirectory, NSDownloadsDirectory, NSInputMethodsDirectory, NSMoviesDirectory, NSMusicDirectory, NSPicturesDirectory,
  NSPrinterDescriptionDirectory, NSSharedPublicDirectory, NSPreferencePanesDirectory, NSApplicationScriptsDirectory, NSItemReplacementDirectory = 99, NSAllApplicationsDirectory, NSAllLibrariesDirectory, NSTrashDirectory };
typedef NS_OPTIONS(NSUInteger, NSSearchPathDomainMask) { NSUserDomainMask = 1, NSLocalDomainMask = 2, NSNetworkDomainMask = 4, NSSystemDomainMask = 8, NSAllDomainsMask = 0xffff };
typedef NS_OPTIONS(NSUInteger, NSDirectoryEnumerationOptions) { NSDirectoryEnumerationSkipsSubdirectoryDescendants = 1, NSDirectoryEnumerationSkipsPackageDescendants = 2, NSDirectoryEnumerationSkipsHiddenFiles = 4, NSDirectoryEnumerationIncludesDirectoriesPostOrder = 8, NSDirectoryEnumerationProducesRelativePathURLs = 16 };
typedef NS_OPTIONS(NSUInteger, NSFileManagerItemReplacementOptions) { NSFileManagerItemReplacementUsingNewMetadataOnly = 1, NSFileManagerItemReplacementWithoutDeletingBackupItem = 2 };
typedef NS_OPTIONS(NSUInteger, NSVolumeEnumerationOptions) { NSVolumeEnumerationSkipHiddenVolumes = 2, NSVolumeEnumerationProduceFileReferenceURLs = 4 };
FOUNDATION_EXPORT NSArray<NSString *> *NSSearchPathForDirectoriesInDomains(NSSearchPathDirectory d, NSSearchPathDomainMask domains, BOOL expand);
FOUNDATION_EXPORT NSString *NSOpenStepRootDirectory(void);
FOUNDATION_EXPORT NSFileAttributeKey const NSFileType, NSFileSize, NSFileModificationDate, NSFileReferenceCount, NSFileDeviceIdentifier, NSFileOwnerAccountName, NSFileGroupOwnerAccountName, NSFilePosixPermissions, NSFileSystemNumber, NSFileSystemFileNumber,
    NSFileExtensionHidden, NSFileHFSCreatorCode, NSFileHFSTypeCode, NSFileImmutable, NSFileAppendOnly, NSFileCreationDate, NSFileOwnerAccountID, NSFileGroupOwnerAccountID, NSFileBusy, NSFileSystemSize, NSFileSystemFreeSize, NSFileSystemNodes, NSFileSystemFreeNodes;
FOUNDATION_EXPORT NSFileAttributeType const NSFileTypeDirectory, NSFileTypeRegular, NSFileTypeSymbolicLink, NSFileTypeSocket, NSFileTypeCharacterSpecial, NSFileTypeBlockSpecial, NSFileTypeUnknown;
FOUNDATION_EXPORT NSURLResourceKey const NSURLNameKey, NSURLLocalizedNameKey, NSURLIsRegularFileKey, NSURLIsDirectoryKey, NSURLIsSymbolicLinkKey, NSURLIsVolumeKey, NSURLIsPackageKey, NSURLIsApplicationKey, NSURLIsHiddenKey, NSURLIsReadableKey, NSURLIsWritableKey, NSURLIsExecutableKey,
    NSURLCreationDateKey, NSURLContentAccessDateKey, NSURLContentModificationDateKey, NSURLAttributeModificationDateKey, NSURLLinkCountKey, NSURLParentDirectoryURLKey, NSURLVolumeURLKey, NSURLTypeIdentifierKey, NSURLContentTypeKey, NSURLPathKey, NSURLFileSizeKey, NSURLTotalFileSizeKey, NSURLFileAllocatedSizeKey,
    NSURLTotalFileAllocatedSizeKey, NSURLFileResourceTypeKey, NSURLIsExcludedFromBackupKey, NSURLQuarantinePropertiesKey, NSURLVolumeTotalCapacityKey, NSURLVolumeAvailableCapacityKey, NSURLVolumeNameKey, NSURLVolumeIsReadOnlyKey;
FOUNDATION_EXPORT NSURLFileResourceType const NSURLFileResourceTypeRegular, NSURLFileResourceTypeDirectory, NSURLFileResourceTypeSymbolicLink, NSURLFileResourceTypeNamedPipe, NSURLFileResourceTypeCharacterSpecial, NSURLFileResourceTypeBlockSpecial, NSURLFileResourceTypeSocket, NSURLFileResourceTypeUnknown;
@interface NSURL (NSURLResources)
- (BOOL)getResourceValue:(out id *)v forKey:(NSURLResourceKey)k error:(out NSError **)e;
- (NSDictionary *)resourceValuesForKeys:(NSArray *)keys error:(NSError **)e;
- (BOOL)setResourceValue:(id)v forKey:(NSURLResourceKey)k error:(NSError **)e;
- (BOOL)setResourceValues:(NSDictionary *)d error:(NSError **)e;
- (void)removeCachedResourceValueForKey:(NSURLResourceKey)k;
- (void)removeAllCachedResourceValues;
@end

@class NSFileManager;
@interface NSDirectoryEnumerator<Item> : NSEnumerator<Item>
@property (readonly, copy) NSDictionary *fileAttributes, *directoryAttributes;
@property (readonly) NSUInteger level;
@property (readonly) BOOL isEnumeratingDirectoryPostOrder;
- (void)skipDescendents;
- (void)skipDescendants;
@end
@protocol NSFileManagerDelegate <NSObject>
@optional
- (BOOL)fileManager:(NSFileManager *)m shouldCopyItemAtPath:(NSString *)a toPath:(NSString *)b;
- (BOOL)fileManager:(NSFileManager *)m shouldRemoveItemAtPath:(NSString *)p;
@end
@interface NSFileManager : NSObject { id _delegate; }
@property (class, readonly, retain) NSFileManager *defaultManager;
@property (assign) id<NSFileManagerDelegate> delegate;
@property (readonly, copy) NSString *currentDirectoryPath;
@property (readonly, copy) NSURL *homeDirectoryForCurrentUser, *temporaryDirectory;
- (NSURL *)homeDirectoryForUser:(NSString *)u;
- (BOOL)changeCurrentDirectoryPath:(NSString *)p;
- (BOOL)fileExistsAtPath:(NSString *)p;
- (BOOL)fileExistsAtPath:(NSString *)p isDirectory:(BOOL *)d;
- (BOOL)isReadableFileAtPath:(NSString *)p;
- (BOOL)isWritableFileAtPath:(NSString *)p;
- (BOOL)isExecutableFileAtPath:(NSString *)p;
- (BOOL)isDeletableFileAtPath:(NSString *)p;
- (BOOL)contentsEqualAtPath:(NSString *)a andPath:(NSString *)b;
- (NSString *)displayNameAtPath:(NSString *)p;
- (NSArray *)componentsToDisplayForPath:(NSString *)p;
- (NSData *)contentsAtPath:(NSString *)p;
- (BOOL)createFileAtPath:(NSString *)p contents:(NSData *)d attributes:(NSDictionary *)a;
- (const char *)fileSystemRepresentationWithPath:(NSString *)p NS_RETURNS_INNER_POINTER;
- (NSString *)stringWithFileSystemRepresentation:(const char *)s length:(NSUInteger)n;
- (NSDictionary *)attributesOfItemAtPath:(NSString *)p error:(NSError **)e;
- (NSDictionary *)attributesOfFileSystemForPath:(NSString *)p error:(NSError **)e;
- (BOOL)setAttributes:(NSDictionary *)a ofItemAtPath:(NSString *)p error:(NSError **)e;
- (NSArray<NSString *> *)directoryContentsAtPath:(NSString *)p;
- (NSArray<NSString *> *)contentsOfDirectoryAtPath:(NSString *)p error:(NSError **)e;
- (NSArray<NSString *> *)subpathsOfDirectoryAtPath:(NSString *)p error:(NSError **)e;
- (NSArray<NSString *> *)subpathsAtPath:(NSString *)p;
- (NSArray<NSURL *> *)contentsOfDirectoryAtURL:(NSURL *)u includingPropertiesForKeys:(NSArray *)k options:(NSDirectoryEnumerationOptions)o error:(NSError **)e;
- (NSDirectoryEnumerator<NSString *> *)enumeratorAtPath:(NSString *)p;
- (NSDirectoryEnumerator<NSURL *> *)enumeratorAtURL:(NSURL *)u includingPropertiesForKeys:(NSArray *)k options:(NSDirectoryEnumerationOptions)o errorHandler:(BOOL (^)(NSURL *u, NSError *e))h;
- (NSArray<NSURL *> *)mountedVolumeURLsIncludingResourceValuesForKeys:(NSArray *)k options:(NSVolumeEnumerationOptions)o;
- (BOOL)createDirectoryAtPath:(NSString *)p withIntermediateDirectories:(BOOL)all attributes:(NSDictionary *)a error:(NSError **)e;
- (BOOL)createDirectoryAtURL:(NSURL *)u withIntermediateDirectories:(BOOL)all attributes:(NSDictionary *)a error:(NSError **)e;
- (BOOL)createSymbolicLinkAtPath:(NSString *)p withDestinationPath:(NSString *)to error:(NSError **)e;
- (BOOL)createSymbolicLinkAtURL:(NSURL *)u withDestinationURL:(NSURL *)to error:(NSError **)e;
- (NSString *)destinationOfSymbolicLinkAtPath:(NSString *)p error:(NSError **)e;
- (BOOL)copyItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError **)e;
- (BOOL)moveItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError **)e;
- (BOOL)linkItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError **)e;
- (BOOL)removeItemAtPath:(NSString *)p error:(NSError **)e;
- (BOOL)copyItemAtURL:(NSURL *)a toURL:(NSURL *)b error:(NSError **)e;
- (BOOL)moveItemAtURL:(NSURL *)a toURL:(NSURL *)b error:(NSError **)e;
- (BOOL)linkItemAtURL:(NSURL *)a toURL:(NSURL *)b error:(NSError **)e;
- (BOOL)removeItemAtURL:(NSURL *)u error:(NSError **)e;
- (BOOL)trashItemAtURL:(NSURL *)u resultingItemURL:(NSURL **)to error:(NSError **)e;
- (BOOL)replaceItemAtURL:(NSURL *)u withItemAtURL:(NSURL *)n backupItemName:(NSString *)b options:(NSFileManagerItemReplacementOptions)o resultingItemURL:(NSURL **)to error:(NSError **)e;
- (NSArray<NSURL *> *)URLsForDirectory:(NSSearchPathDirectory)d inDomains:(NSSearchPathDomainMask)domains;
- (NSURL *)URLForDirectory:(NSSearchPathDirectory)d inDomain:(NSSearchPathDomainMask)domain appropriateForURL:(NSURL *)u create:(BOOL)c error:(NSError **)e;
@end
@interface NSDictionary (NSFileAttributes)
@property (readonly) unsigned long long fileSize;
@property (readonly, copy) NSDate *fileModificationDate, *fileCreationDate;
@property (readonly, copy) NSString *fileType, *fileOwnerAccountName, *fileGroupOwnerAccountName;
@property (readonly) NSUInteger filePosixPermissions, fileSystemFileNumber;
@property (readonly) NSInteger fileSystemNumber;
@end

FOUNDATION_EXPORT NSNotificationName const NSFileHandleReadCompletionNotification, NSFileHandleReadToEndOfFileCompletionNotification, NSFileHandleConnectionAcceptedNotification, NSFileHandleDataAvailableNotification, NSTaskDidTerminateNotification;
FOUNDATION_EXPORT NSString *const NSFileHandleNotificationDataItem, *const NSFileHandleNotificationFileHandleItem;
@interface NSFileHandle : NSObject { int _file; BOOL _owned; void (^_reader)(NSFileHandle *), (^_writer)(NSFileHandle *); id _read_source, _write_source; }
@property (class, readonly, retain) NSFileHandle *fileHandleWithStandardInput, *fileHandleWithStandardOutput, *fileHandleWithStandardError, *fileHandleWithNullDevice;
+ (instancetype)fileHandleForReadingAtPath:(NSString *)p;
+ (instancetype)fileHandleForWritingAtPath:(NSString *)p;
+ (instancetype)fileHandleForUpdatingAtPath:(NSString *)p;
+ (instancetype)fileHandleForReadingFromURL:(NSURL *)u error:(NSError **)e;
+ (instancetype)fileHandleForWritingToURL:(NSURL *)u error:(NSError **)e;
+ (instancetype)fileHandleForUpdatingURL:(NSURL *)u error:(NSError **)e;
- (instancetype)initWithFileDescriptor:(int)f;
- (instancetype)initWithFileDescriptor:(int)f closeOnDealloc:(BOOL)c;
@property (readonly) int fileDescriptor;
@property (readonly, copy) NSData *availableData;
- (NSData *)readDataToEndOfFile;
- (NSData *)readDataOfLength:(NSUInteger)n;
- (NSData *)readDataToEndOfFileAndReturnError:(NSError **)e;
- (NSData *)readDataUpToLength:(NSUInteger)n error:(NSError **)e;
- (void)writeData:(NSData *)d;
- (BOOL)writeData:(NSData *)d error:(NSError **)e;
@property (readonly) unsigned long long offsetInFile;
- (unsigned long long)seekToEndOfFile;
- (void)seekToFileOffset:(unsigned long long)o;
- (void)truncateFileAtOffset:(unsigned long long)o;
- (void)synchronizeFile;
- (void)closeFile;
- (BOOL)closeAndReturnError:(NSError **)e;
- (void)readInBackgroundAndNotify;
- (void)readToEndOfFileInBackgroundAndNotify;
- (void)waitForDataInBackgroundAndNotify;
@property (copy) void (^readabilityHandler)(NSFileHandle *h);
@property (copy) void (^writeabilityHandler)(NSFileHandle *h);
@end
@interface NSPipe : NSObject { NSFileHandle *_read, *_write; }
+ (NSPipe *)pipe;
@property (readonly, retain) NSFileHandle *fileHandleForReading, *fileHandleForWriting;
@end
typedef NS_ENUM(NSInteger, NSTaskTerminationReason) { NSTaskTerminationReasonExit = 1, NSTaskTerminationReasonUncaughtSignal };
@interface NSTask : NSObject { NSString *_path, *_folder; NSArray *_arguments; NSDictionary *_environment; id _input, _output, _errors; void (^_handler)(NSTask *); NSCondition *_state; int _pid, _status; BOOL _started, _ended; NSInteger _quality; }
+ (NSTask *)launchedTaskWithLaunchPath:(NSString *)p arguments:(NSArray *)a;
+ (NSTask *)launchedTaskWithExecutableURL:(NSURL *)u arguments:(NSArray *)a error:(NSError **)e terminationHandler:(void (^)(NSTask *))h;
@property (copy) NSURL *executableURL, *currentDirectoryURL;
@property (copy) NSString *launchPath, *currentDirectoryPath;
@property (copy) NSArray *arguments;
@property (copy) NSDictionary *environment;
@property (retain) id standardInput, standardOutput, standardError;
@property (copy) void (^terminationHandler)(NSTask *t);
@property NSQualityOfService qualityOfService;
- (void)launch;
- (BOOL)launchAndReturnError:(NSError **)e;
- (void)interrupt;
- (void)terminate;
- (BOOL)suspend;
- (BOOL)resume;
- (void)waitUntilExit;
@property (readonly) int processIdentifier, terminationStatus;
@property (readonly, getter=isRunning) BOOL running;
@property (readonly) NSTaskTerminationReason terminationReason;
@end

FOUNDATION_EXPORT NSNotificationName const NSBundleDidLoadNotification;
FOUNDATION_EXPORT NSString *const NSLoadedClasses;
enum { NSBundleExecutableArchitectureI386 = 7, NSBundleExecutableArchitecturePPC = 0x12, NSBundleExecutableArchitectureX86_64 = 0x01000007, NSBundleExecutableArchitectureARM64 = 0x0100000c };
@interface NSBundle : NSObject { CFBundleRef _bundle; NSString *_path; Class _principal; }
@property (class, readonly, retain) NSBundle *mainBundle;
@property (class, readonly, copy) NSArray<NSBundle *> *allBundles, *allFrameworks;
+ (instancetype)bundleWithPath:(NSString *)p;
+ (instancetype)bundleWithURL:(NSURL *)u;
+ (NSBundle *)bundleForClass:(Class)c;
+ (NSBundle *)bundleWithIdentifier:(NSString *)i;
- (instancetype)initWithPath:(NSString *)p;
- (instancetype)initWithURL:(NSURL *)u;
- (BOOL)load;
- (BOOL)unload;
- (BOOL)preflightAndReturnError:(NSError **)e;
- (BOOL)loadAndReturnError:(NSError **)e;
@property (readonly, getter=isLoaded) BOOL loaded;
@property (readonly, copy) NSURL *bundleURL, *resourceURL, *executableURL, *privateFrameworksURL, *sharedFrameworksURL, *sharedSupportURL, *builtInPlugInsURL, *appStoreReceiptURL;
@property (readonly, copy) NSString *bundlePath, *resourcePath, *executablePath, *privateFrameworksPath, *sharedFrameworksPath, *sharedSupportPath, *builtInPlugInsPath, *bundleIdentifier, *developmentLocalization;
- (NSURL *)URLForAuxiliaryExecutable:(NSString *)n;
- (NSString *)pathForAuxiliaryExecutable:(NSString *)n;
+ (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t inDirectory:(NSString *)d;
+ (NSArray<NSString *> *)pathsForResourcesOfType:(NSString *)t inDirectory:(NSString *)d;
- (NSURL *)URLForResource:(NSString *)n withExtension:(NSString *)t;
- (NSURL *)URLForResource:(NSString *)n withExtension:(NSString *)t subdirectory:(NSString *)d;
- (NSURL *)URLForResource:(NSString *)n withExtension:(NSString *)t subdirectory:(NSString *)d localization:(NSString *)l;
- (NSArray<NSURL *> *)URLsForResourcesWithExtension:(NSString *)t subdirectory:(NSString *)d;
- (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t;
- (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t inDirectory:(NSString *)d;
- (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t inDirectory:(NSString *)d forLocalization:(NSString *)l;
- (NSArray<NSString *> *)pathsForResourcesOfType:(NSString *)t inDirectory:(NSString *)d;
- (NSString *)localizedStringForKey:(NSString *)k value:(NSString *)v table:(NSString *)t;
@property (readonly, copy) NSDictionary *infoDictionary, *localizedInfoDictionary;
- (id)objectForInfoDictionaryKey:(NSString *)k;
- (Class)classNamed:(NSString *)n;
@property (readonly) Class principalClass;
@property (readonly, copy) NSArray<NSString *> *localizations, *preferredLocalizations;
+ (NSArray<NSString *> *)preferredLocalizationsFromArray:(NSArray *)a;
+ (NSArray<NSString *> *)preferredLocalizationsFromArray:(NSArray *)a forPreferences:(NSArray *)p;
@property (readonly, copy) NSArray<NSNumber *> *executableArchitectures;
@end
#define NSLocalizedString(k, comment) [[NSBundle mainBundle] localizedStringForKey:(k) value:@"" table:nil]
#define NSLocalizedStringFromTable(k, t, comment) [[NSBundle mainBundle] localizedStringForKey:(k) value:@"" table:(t)]
#define NSLocalizedStringFromTableInBundle(k, t, b, comment) [(b) localizedStringForKey:(k) value:@"" table:(t)]
#define NSLocalizedStringWithDefaultValue(k, t, b, v, comment) [(b) localizedStringForKey:(k) value:(v) table:(t)]
