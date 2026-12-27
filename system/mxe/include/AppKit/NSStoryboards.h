/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. */
#pragma once
#import <AppKit/NSNibs.h>
#import <AppKit/NSViewControllers.h>
NS_ASSUME_NONNULL_BEGIN
typedef NSString *NSStoryboardName;
typedef NSString *NSStoryboardSceneIdentifier;
typedef NSString *NSStoryboardSegueIdentifier;
typedef __kindof NSResponder *_Nullable (^NSStoryboardControllerCreator)(NSCoder *coder);
@interface NSStoryboard : NSObject
@property (class, readonly, strong, nullable) NSStoryboard *mainStoryboard;
+ (instancetype)storyboardWithName:(NSStoryboardName)n bundle:(nullable NSBundle *)b;
- (nullable id)instantiateInitialController;
- (id)instantiateControllerWithIdentifier:(NSStoryboardSceneIdentifier)n;
- (nullable id)instantiateInitialControllerWithCreator:(nullable NSStoryboardControllerCreator)f;
- (id)instantiateControllerWithIdentifier:(NSStoryboardSceneIdentifier)n creator:(nullable NSStoryboardControllerCreator)f;
@end
@interface NSStoryboardSegue : NSObject
+ (instancetype)segueWithIdentifier:(NSStoryboardSegueIdentifier)n source:(id)a destination:(id)b performHandler:(void (^)(void))f;
- (instancetype)initWithIdentifier:(NSStoryboardSegueIdentifier)n source:(id)a destination:(id)b;
@property (readonly, copy, nullable) NSStoryboardSegueIdentifier identifier;
@property (readonly, strong) id sourceController;
@property (readonly, strong) id destinationController;
- (void)perform;
@end
@protocol NSSeguePerforming <NSObject>
@optional
- (void)prepareForSegue:(NSStoryboardSegue *)s sender:(nullable id)sender;
- (void)performSegueWithIdentifier:(NSStoryboardSegueIdentifier)n sender:(nullable id)sender;
- (BOOL)shouldPerformSegueWithIdentifier:(NSStoryboardSegueIdentifier)n sender:(nullable id)sender;
@end
@interface NSViewController (NSStoryboard) <NSSeguePerforming>
@property (readonly, strong, nullable) NSStoryboard *storyboard;
@end
@interface NSWindowController (NSStoryboard) <NSSeguePerforming>
@property (readonly, strong, nullable) NSStoryboard *storyboard;
@property (strong, nullable) NSViewController *contentViewController;
@end
NS_ASSUME_NONNULL_END
