// What the parts of the text system know of each other.
#pragma once
#import "view.h"
@class MXELayout;
@interface NSLayoutManager () { @public NSTextStorage *_storage; NSMutableArray *_containers; __weak id _delegate; NSInteger _behavior; BOOL _screenFonts; MXELayout *_made; NSMutableAttributedString *_shown; NSMutableData *_rects; }
// The text or how it looks has changed.
- (void)_forget;
@end
@interface NSTextStorage (MXEEdits)
- (void)_edited:(NSUInteger)mask range:(NSRange)r by:(NSInteger)d;
@end
@interface NSTextContainer () { @public NSLayoutManager *_manager; NSTextView *_view; NSSize _size; CGFloat _padding; BOOL _wide, _high; }
@end

