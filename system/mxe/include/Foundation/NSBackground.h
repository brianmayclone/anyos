/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSString.h>
typedef NS_ENUM(NSInteger, NSBackgroundActivityResult) { NSBackgroundActivityResultFinished = 1, NSBackgroundActivityResultDeferred = 2 };
typedef void (^NSBackgroundActivityCompletionHandler)(NSBackgroundActivityResult);
@interface NSBackgroundActivityScheduler : NSObject { NSString *_name; NSTimeInterval _interval, _tolerance; NSInteger _quality; BOOL _repeats; unsigned long _round; }
- (instancetype)initWithIdentifier:(NSString *)n;
@property (readonly, copy) NSString *identifier;
@property NSInteger qualityOfService;
@property BOOL repeats;
@property NSTimeInterval interval, tolerance;
@property (readonly) BOOL shouldDefer;
- (void)scheduleWithBlock:(void (^)(NSBackgroundActivityCompletionHandler))b;
- (void)invalidate;
@end
