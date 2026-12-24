/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSDragging.h>
@class NSFilePromiseProvider, NSOperationQueue;
NS_ASSUME_NONNULL_BEGIN
@protocol NSFilePromiseProviderDelegate <NSObject>
- (NSString *)filePromiseProvider:(NSFilePromiseProvider *)p fileNameForType:(NSString *)t;
- (void)filePromiseProvider:(NSFilePromiseProvider *)p writePromiseToURL:(NSURL *)u completionHandler:(void (^)(NSError *_Nullable))b;
@optional
- (NSOperationQueue *)operationQueueForFilePromiseProvider:(NSFilePromiseProvider *)p;
@end
// A file that is only written once somebody takes it.
@interface NSFilePromiseProvider : NSObject
- (instancetype)initWithFileType:(NSString *)t delegate:(id<NSFilePromiseProviderDelegate>)d;
@property (copy) NSString *fileType;
@property (assign, nullable) id<NSFilePromiseProviderDelegate> delegate;
@property (strong, nullable) id userInfo;
- (NSArray<NSString *> *)writableTypesForPasteboard:(NSPasteboard *)p;
- (nullable id)pasteboardPropertyListForType:(NSString *)t;
@end
@interface NSFilePromiseReceiver : NSObject
+ (NSArray<NSString *> *)readableDraggedTypes;
@property (readonly, copy) NSArray<NSString *> *fileTypes, *fileNames;
- (void)receivePromisedFilesAtDestination:(NSURL *)u options:(NSDictionary *)o operationQueue:(NSOperationQueue *)q reader:(void (^)(NSURL *, NSError *_Nullable))b;
@end
NS_ASSUME_NONNULL_END
