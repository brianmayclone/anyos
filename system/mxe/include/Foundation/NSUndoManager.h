/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <Foundation/NSString.h>
#import <Foundation/NSCollections.h>
typedef NSString *NSUndoManagerUserInfoKey;
FOUNDATION_EXPORT NSString *const NSUndoManagerCheckpointNotification, *const NSUndoManagerWillUndoChangeNotification,
    *const NSUndoManagerWillRedoChangeNotification, *const NSUndoManagerDidUndoChangeNotification,
    *const NSUndoManagerDidRedoChangeNotification, *const NSUndoManagerDidOpenUndoGroupNotification,
    *const NSUndoManagerWillCloseUndoGroupNotification, *const NSUndoManagerDidCloseUndoGroupNotification;
FOUNDATION_EXPORT NSUndoManagerUserInfoKey const NSUndoManagerGroupIsDiscardableKey;
static const NSUInteger NSUndoCloseGroupingRunLoopOrdering = 350000;

@interface NSUndoManager : NSObject {
    NSMutableArray *_undo, *_redo, *_open, *_modes;
    void *_observer;
    NSUInteger _limit;
    NSInteger _disabled;
    int _state;
    BOOL _byEvent, _automatic, _changed;
}
- (void)beginUndoGrouping;
- (void)endUndoGrouping;
@property (readonly) NSInteger groupingLevel;
- (void)disableUndoRegistration;
- (void)enableUndoRegistration;
@property (readonly, getter=isUndoRegistrationEnabled) BOOL undoRegistrationEnabled;
@property BOOL groupsByEvent;
@property NSUInteger levelsOfUndo;
@property (copy) NSArray *runLoopModes;
- (void)undo;
- (void)redo;
- (void)undoNestedGroup;
@property (readonly) BOOL canUndo, canRedo;
@property (readonly, getter=isUndoing) BOOL undoing;
@property (readonly, getter=isRedoing) BOOL redoing;
- (void)removeAllActions;
- (void)removeAllActionsWithTarget:(id)t;
- (void)registerUndoWithTarget:(id)t selector:(SEL)s object:(id)o;
- (void)registerUndoWithTarget:(id)t handler:(void (^)(id target))b;
- (id)prepareWithInvocationTarget:(id)t;
- (void)setActionIsDiscardable:(BOOL)d;
@property (readonly) BOOL undoActionIsDiscardable, redoActionIsDiscardable;
@property (readonly, copy) NSString *undoActionName, *redoActionName, *undoMenuItemTitle, *redoMenuItemTitle;
- (void)setActionName:(NSString *)n;
- (NSString *)undoMenuTitleForUndoActionName:(NSString *)n;
- (NSString *)redoMenuTitleForUndoActionName:(NSString *)n;
@end
