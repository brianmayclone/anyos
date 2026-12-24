/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. */
#pragma once
#include <AppKit/NSEvents.h>
@class NSUserActivity;
NS_ASSUME_NONNULL_BEGIN
@interface NSResponder (NSUserActivity)
@property (retain, nullable) NSUserActivity *userActivity;
- (void)updateUserActivityState:(NSUserActivity *)a;
@end
NS_ASSUME_NONNULL_END
