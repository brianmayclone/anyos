/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSString.h>
#import <Foundation/NSCollections.h>
@class NSURL, NSNumber;
typedef NSString *NSProgressKind, *NSProgressFileOperationKind, *NSProgressUserInfoKey;
FOUNDATION_EXPORT NSProgressKind const NSProgressKindFile;
FOUNDATION_EXPORT NSProgressFileOperationKind const NSProgressFileOperationKindDownloading, NSProgressFileOperationKindReceiving,
    NSProgressFileOperationKindCopying, NSProgressFileOperationKindDecompressingAfterDownloading, NSProgressFileOperationKindUploading;
FOUNDATION_EXPORT NSProgressUserInfoKey const NSProgressEstimatedTimeRemainingKey, NSProgressThroughputKey, NSProgressFileOperationKindKey,
    NSProgressFileURLKey, NSProgressFileTotalCountKey, NSProgressFileCompletedCountKey;

@interface NSProgress : NSObject {
    NSProgress *_parent;
    NSMutableArray *_children;
    NSMutableDictionary *_info;
    NSString *_kind, *_text, *_more;
    int64_t _total, _done, _share, _pending;
    BOOL _fixed, _pausable, _cancelled, _paused;
    void (^_onCancel)(void), (^_onPause)(void), (^_onResume)(void);
}
+ (NSProgress *)currentProgress;
+ (NSProgress *)progressWithTotalUnitCount:(int64_t)n;
+ (NSProgress *)discreteProgressWithTotalUnitCount:(int64_t)n;
+ (NSProgress *)progressWithTotalUnitCount:(int64_t)n parent:(NSProgress *)p pendingUnitCount:(int64_t)c;
- (instancetype)initWithParent:(NSProgress *)p userInfo:(NSDictionary *)i;
- (void)becomeCurrentWithPendingUnitCount:(int64_t)n;
- (void)resignCurrent;
- (void)addChild:(NSProgress *)c withPendingUnitCount:(int64_t)n;
@property int64_t totalUnitCount, completedUnitCount;
@property (readonly) double fractionCompleted;
@property (readonly, getter=isIndeterminate) BOOL indeterminate;
@property (readonly, getter=isFinished) BOOL finished;
@property (getter=isCancellable) BOOL cancellable;
@property (getter=isPausable) BOOL pausable;
@property (readonly, getter=isCancelled) BOOL cancelled;
@property (readonly, getter=isPaused) BOOL paused;
@property (copy) void (^cancellationHandler)(void), (^pausingHandler)(void), (^resumingHandler)(void);
@property (copy) NSString *localizedDescription, *localizedAdditionalDescription;
@property (copy) NSProgressKind kind;
@property (copy) NSProgressFileOperationKind fileOperationKind;
@property (copy) NSURL *fileURL;
@property (copy) NSNumber *estimatedTimeRemaining, *throughput, *fileTotalCount, *fileCompletedCount;
@property (readonly, copy) NSDictionary *userInfo;
- (void)setUserInfoObject:(id)o forKey:(NSProgressUserInfoKey)k;
- (void)cancel;
- (void)pause;
- (void)resume;
- (void)publish;
- (void)unpublish;
@end
@protocol NSProgressReporting <NSObject>
@property (readonly) NSProgress *progress;
@end
