// What the files of documents know of each other.
#pragma once
#import "kit.h"

@interface NSDocument () {
@public
  NSMutableArray *_controllers;
  NSString *_name;
  NSInteger _changes;
  NSUndoManager *_undo;
  NSUInteger _untitled; // counts the new documents of a program
  BOOL _differentSource, _closing, _noUndo;
}
@property (weak) NSDocumentController *mxeOwner;
- (void)_told; // its windows show the name and whether there are changes
- (void)_left:(NSWindowController *)c; // the user closed a window
- (BOOL)_mayClose; // asks about changes and waits for the answer
@end
@interface NSDocumentController (MXEApplication)
- (BOOL)_mayQuit;
- (BOOL)_openPaths:(NSArray *)files;
@end
