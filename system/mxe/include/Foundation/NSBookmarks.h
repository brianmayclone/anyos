/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSFiles.h>
@class NSData, NSError;
typedef NS_OPTIONS(NSUInteger, NSURLBookmarkCreationOptions) {
    NSURLBookmarkCreationMinimalBookmark = 1 << 9, NSURLBookmarkCreationSuitableForBookmarkFile = 1 << 10,
    NSURLBookmarkCreationWithSecurityScope = 1 << 11, NSURLBookmarkCreationSecurityScopeAllowOnlyReadAccess = 1 << 12
};
typedef NS_OPTIONS(NSUInteger, NSURLBookmarkResolutionOptions) {
    NSURLBookmarkResolutionWithoutUI = 1 << 8, NSURLBookmarkResolutionWithoutMounting = 1 << 9, NSURLBookmarkResolutionWithSecurityScope = 1 << 10
};
@interface NSURL (NSBookmarks)
- (NSData *)bookmarkDataWithOptions:(NSURLBookmarkCreationOptions)o includingResourceValuesForKeys:(NSArray *)k relativeToURL:(NSURL *)u error:(NSError **)e;
+ (instancetype)URLByResolvingBookmarkData:(NSData *)d options:(NSURLBookmarkResolutionOptions)o relativeToURL:(NSURL *)u bookmarkDataIsStale:(BOOL *)s error:(NSError **)e;
- (BOOL)startAccessingSecurityScopedResource;
- (void)stopAccessingSecurityScopedResource;
@end
@interface NSFileManager (NSContainers)
- (NSURL *)containerURLForSecurityApplicationGroupIdentifier:(NSString *)i;
@end
