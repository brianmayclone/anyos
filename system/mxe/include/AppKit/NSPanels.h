/* Part of the macOS interface that MXE provides. Written from public
   documentation and from the names that programs use. */
#pragma once
#import <AppKit/NSViews.h>
NS_ASSUME_NONNULL_BEGIN
@class NSSavePanel;
@protocol NSOpenSavePanelDelegate <NSObject>
@optional
- (BOOL)panel:(id)p shouldEnableURL:(NSURL *)u; - (BOOL)panel:(id)p validateURL:(NSURL *)u error:(NSError **)e; - (void)panel:(id)p didChangeToDirectoryURL:(nullable NSURL *)u;
@end
@interface NSSavePanel : NSPanel
+ (NSSavePanel *)savePanel;
@property (readonly, copy, nullable) NSURL *URL; @property (copy, nullable) NSURL *directoryURL; @property (copy, nullable) NSArray<NSString *> *allowedFileTypes; @property (copy) NSArray *allowedContentTypes;
@property BOOL allowsOtherFileTypes, canCreateDirectories, canSelectHiddenExtension, extensionHidden, treatsFilePackagesAsDirectories, showsHiddenFiles, showsTagField; @property (getter=isExpanded, readonly) BOOL expanded;
@property (copy, null_resettable) NSString *prompt, *message, *nameFieldLabel, *nameFieldStringValue; @property (strong, nullable) NSView *accessoryView;
- (NSModalResponse)runModal; - (void)beginWithCompletionHandler:(void (^)(NSModalResponse r))h; - (void)beginSheetModalForWindow:(NSWindow *)w completionHandler:(void (^)(NSModalResponse r))h; - (void)validateVisibleColumns; - (void)ok:(nullable id)s; - (void)cancel:(nullable id)s;
@end
@interface NSSavePanel (Older)
- (nullable NSString *)filename; - (nullable NSString *)requiredFileType; - (void)setRequiredFileType:(nullable NSString *)t; - (void)setDirectory:(nullable NSString *)d; - (NSInteger)runModalForDirectory:(nullable NSString *)d file:(nullable NSString *)f;
@end
@interface NSOpenPanel : NSSavePanel
+ (NSOpenPanel *)openPanel;
@property (readonly, copy) NSArray<NSURL *> *URLs; @property BOOL canChooseFiles, canChooseDirectories, allowsMultipleSelection, resolvesAliases, canDownloadUbiquitousContents, canResolveUbiquitousConflicts; @property (getter=isAccessoryViewDisclosed) BOOL accessoryViewDisclosed;
- (NSArray<NSString *> *)filenames;
@end
NS_ASSUME_NONNULL_END
