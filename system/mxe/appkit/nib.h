// What storyboards need from the loader of interface files.
#pragma once
#import "view.h"

@interface NSNib (MXEOutside)
// `outside` names the objects that the file only refers to.
- (BOOL)_instantiateWithOwner:(id)o objects:(NSArray **)top outside:(NSDictionary *)outside;
@end

@interface NSStoryboard (MXEFiles)
- (NSString *)_folder; - (NSBundle *)_bundle;
@end

@interface NSViewController (MXEStoryboard)
// The file with the view lies in the folder of the storyboard.
- (void)_from:(NSStoryboard *)s;
@end
@interface NSWindowController (MXEStoryboard)
// All parts of the scene are there and connected.
- (void)_settle;
@end
