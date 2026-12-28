/* Part of the macOS interface that MXE provides. Written from the public
 * documentation. Protocols that programs name although AppKit has no use of its
 * own for all of them here. */
#pragma once
#import <AppKit/NSEvents.h>
NS_ASSUME_NONNULL_BEGIN
@protocol NSTextInputClient
- (void)insertText:(id)s replacementRange:(NSRange)r; - (void)doCommandBySelector:(SEL)a; - (void)setMarkedText:(id)s selectedRange:(NSRange)r replacementRange:(NSRange)old; - (void)unmarkText;
- (NSRange)selectedRange; - (NSRange)markedRange; - (BOOL)hasMarkedText; - (nullable NSAttributedString *)attributedSubstringForProposedRange:(NSRange)r actualRange:(nullable NSRange *)a;
- (NSArray<NSString *> *)validAttributesForMarkedText; - (NSRect)firstRectForCharacterRange:(NSRange)r actualRange:(nullable NSRange *)a; - (NSUInteger)characterIndexForPoint:(NSPoint)p;
@optional
- (NSAttributedString *)attributedString; - (CGFloat)fractionOfDistanceThroughGlyphForPoint:(NSPoint)p; - (CGFloat)baselineDeltaForCharacterAtIndex:(NSUInteger)i; - (NSInteger)windowLevel; - (BOOL)drawsVerticallyForCharacterAtIndex:(NSUInteger)i;
@end
@protocol NSServicesMenuRequestor <NSObject>
@optional
- (BOOL)writeSelectionToPasteboard:(NSPasteboard *)p types:(NSArray<NSString *> *)t; - (BOOL)readSelectionFromPasteboard:(NSPasteboard *)p;
@end
@protocol NSUserInterfaceItemIdentification
@property (copy, nullable) NSString *identifier;
@end
@protocol NSStandardKeyBindingResponding <NSObject>
@optional
- (void)insertText:(id)s; - (void)doCommandBySelector:(SEL)a; - (void)cancelOperation:(nullable id)s; - (void)insertNewline:(nullable id)s; - (void)insertTab:(nullable id)s; - (void)deleteBackward:(nullable id)s; - (void)deleteForward:(nullable id)s;
- (void)moveLeft:(nullable id)s; - (void)moveRight:(nullable id)s; - (void)moveUp:(nullable id)s; - (void)moveDown:(nullable id)s; - (void)selectAll:(nullable id)s;
@end
NS_ASSUME_NONNULL_END
