#pragma once
#import <Foundation/Foundation.h>

@class NSWindowController;
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSUInteger, NSDocumentChangeType) {
    NSChangeDone = 0, NSChangeUndone = 1, NSChangeCleared = 2,
    NSChangeReadOtherContents = 3, NSChangeAutosaved = 4, NSChangeRedone = 5
};

// Data-backed documents. The subclass supplies the format-specific methods.
@interface NSDocument : NSObject
@property (copy, nullable) NSURL *fileURL;
@property (copy, nullable) NSString *fileType;
@property (readonly, copy) NSString *displayName;
@property (strong, nullable) NSUndoManager *undoManager;
@property BOOL hasUndoManager;
@property (readonly, getter=isDocumentEdited) BOOL documentEdited;
- (nullable instancetype)initWithType:(NSString *)type error:(NSError **)error;
- (nullable instancetype)initWithContentsOfURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (nullable NSData *)dataOfType:(NSString *)type error:(NSError **)error;
- (BOOL)readFromData:(NSData *)data ofType:(NSString *)type error:(NSError **)error;
- (BOOL)readFromURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (BOOL)writeToURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (void)updateChangeCount:(NSDocumentChangeType)change;
@property (readonly, copy) NSArray<NSWindowController *> *windowControllers;
- (void)makeWindowControllers;
- (void)addWindowController:(NSWindowController *)controller;
- (void)removeWindowController:(NSWindowController *)controller;
- (void)showWindows;
- (BOOL)canCloseDocument;
- (void)close;
@end
NS_ASSUME_NONNULL_END
