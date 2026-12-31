// What a text view keeps while it handles keys and the mouse itself.
#pragma once
#import "kit.h"

@interface MXETextState : NSObject { @public NSUInteger anchor, head, unit; NSRange start; CGFloat goal; BOOL pressed; id typing; }
@end
@interface NSTextView (MXECanvas)
- (void)_grow; // as large as its text
- (void)_show:(NSUInteger)i; // scrolls to a character
- (void)_remember:(NSRange)r length:(NSUInteger)n; // for undo
- (void)_cutAway:(NSString *)s;
- (NSUInteger)characterIndexForInsertionAtPoint:(NSPoint)p;
- (BOOL)shouldDrawInsertionPoint;
- (void)drawViewBackgroundInRect:(NSRect)r;
@end
// In text.m
@interface NSTextView (MXEText)
- (NSRect)_caretAt:(NSUInteger)i;
- (void)_later;
- (void)_finishEditing;
@end
