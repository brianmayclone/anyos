/* Part of the macOS interface that MXE provides. Written from public
   documentation and from the names that programs use. */
#pragma once
#import <AppKit/NSViews.h>
#import <AppKit/NSControls.h>
NS_ASSUME_NONNULL_BEGIN
@class NSTextView, NSTextStorage, NSLayoutManager, NSTextContainer;
APPKIT_EXTERN NSNotificationName const NSTextDidBeginEditingNotification, NSTextDidChangeNotification, NSTextDidEndEditingNotification, NSTextViewDidChangeSelectionNotification;

@protocol NSTextDelegate <NSObject>
@optional
- (void)textDidBeginEditing:(NSNotification *)n; - (void)textDidChange:(NSNotification *)n; - (void)textDidEndEditing:(NSNotification *)n;
@end
@protocol NSTextViewDelegate <NSTextDelegate>
@optional
- (BOOL)textView:(NSTextView *)v shouldChangeTextInRange:(NSRange)r replacementString:(nullable NSString *)s;
- (void)textViewDidChangeSelection:(NSNotification *)n;
@end
APPKIT_EXTERN NSNotificationName const NSTextStorageWillProcessEditingNotification, NSTextStorageDidProcessEditingNotification;
@protocol NSTextStorageDelegate <NSObject>
@optional
- (void)textStorageWillProcessEditing:(NSNotification *)n; - (void)textStorageDidProcessEditing:(NSNotification *)n;
- (void)textStorage:(NSTextStorage *)s willProcessEditing:(NSUInteger)mask range:(NSRange)r changeInLength:(NSInteger)d;
- (void)textStorage:(NSTextStorage *)s didProcessEditing:(NSUInteger)mask range:(NSRange)r changeInLength:(NSInteger)d;
@end

typedef NS_OPTIONS(NSUInteger, NSTextStorageEditActions) {
  NSTextStorageEditedAttributes = 1,
  NSTextStorageEditedCharacters = 2,
};

// The text of a text view. Changes appear there by themselves.
@interface NSTextStorage : NSMutableAttributedString
@property (readonly, copy) NSArray<NSLayoutManager *> *layoutManagers;
@property (assign, nullable) id<NSTextStorageDelegate> delegate;
@property (strong, nullable) NSFont *font;
@property (copy, nullable) NSColor *foregroundColor;
- (void)edited:(NSTextStorageEditActions)mask range:(NSRange)range changeInLength:(NSInteger)delta;
@property (readonly) NSUInteger editedMask;
@property (readonly) NSRange editedRange;
@property (readonly) NSInteger changeInLength;
@property (readonly) BOOL fixesAttributesLazily;
- (void)processEditing;
- (void)fixAttributesInRange:(NSRange)r; - (void)invalidateAttributesInRange:(NSRange)r; - (void)ensureAttributesAreFixedInRange:(NSRange)r;
- (void)addLayoutManager:(NSLayoutManager *)m; - (void)removeLayoutManager:(NSLayoutManager *)m;
@end
@protocol NSGlyphStorage <NSObject>
@property (readonly) NSAttributedString *attributedString;
@property (readonly) NSUInteger layoutOptions;
- (void)insertGlyphs:(const NSGlyph *)glyphs length:(NSUInteger)length forStartingGlyphAtIndex:(NSUInteger)index characterIndex:(NSUInteger)character;
- (void)setIntAttribute:(NSInteger)attribute value:(NSInteger)value forGlyphAtIndex:(NSUInteger)index;
@end

@interface NSGlyphGenerator : NSObject
+ (NSGlyphGenerator *)sharedGlyphGenerator;
- (void)generateGlyphsForGlyphStorage:(id<NSGlyphStorage>)storage desiredNumberOfCharacters:(NSUInteger)count
                          glyphIndex:(NSUInteger *)glyph characterIndex:(NSUInteger *)character;
@end

@interface NSLayoutManager : NSObject <NSCoding>
@property BOOL allowsNonContiguousLayout;
@property (readonly) BOOL hasNonContiguousLayout;
@property (assign, nullable) NSTextStorage *textStorage;
@property (readonly) NSArray<NSTextContainer *> *textContainers;
@property (assign, nullable) id delegate;
- (void)replaceTextStorage:(NSTextStorage *)storage;
- (void)addTextContainer:(NSTextContainer *)c;
- (void)ensureLayoutForGlyphRange:(NSRange)range;
- (void)ensureLayoutForCharacterRange:(NSRange)range;
- (void)invalidateLayoutForCharacterRange:(NSRange)range actualCharacterRange:(nullable NSRange *)actual;
- (void)ensureLayoutForTextContainer:(NSTextContainer *)c;
- (NSRect)usedRectForTextContainer:(NSTextContainer *)c;
- (CGFloat)defaultLineHeightForFont:(NSFont *)f;
@end
// Every UTF-16 unit counts as one glyph.
@interface NSLayoutManager (NSGlyphs)
@property (strong) NSGlyphGenerator *glyphGenerator;
@property (readonly) NSUInteger numberOfGlyphs, firstUnlaidCharacterIndex, firstUnlaidGlyphIndex;
@property (readonly) NSRect extraLineFragmentRect, extraLineFragmentUsedRect;
@property (readonly, nullable) NSTextContainer *extraLineFragmentTextContainer;
@property BOOL backgroundLayoutEnabled;
- (BOOL)isValidGlyphIndex:(NSUInteger)i;
- (uint32_t)glyphAtIndex:(NSUInteger)i;
- (NSUInteger)getGlyphs:(uint32_t *)out range:(NSRange)r;
- (NSUInteger)characterIndexForGlyphAtIndex:(NSUInteger)i;
- (NSUInteger)glyphIndexForCharacterAtIndex:(NSUInteger)i;
- (NSRange)glyphRangeForCharacterRange:(NSRange)r actualCharacterRange:(nullable NSRange *)a;
- (NSRange)characterRangeForGlyphRange:(NSRange)r actualGlyphRange:(nullable NSRange *)a;
- (NSRange)glyphRangeForBoundingRect:(NSRect)bounds inTextContainer:(NSTextContainer *)container;
- (NSRange)glyphRangeForBoundingRectWithoutAdditionalLayout:(NSRect)bounds inTextContainer:(NSTextContainer *)container;
- (NSRange)glyphRangeForTextContainer:(NSTextContainer *)c;
- (nullable NSTextContainer *)textContainerForGlyphAtIndex:(NSUInteger)i effectiveRange:(nullable NSRange *)r;
- (NSRect)lineFragmentRectForGlyphAtIndex:(NSUInteger)i effectiveRange:(nullable NSRange *)r;
- (NSRect)lineFragmentUsedRectForGlyphAtIndex:(NSUInteger)i effectiveRange:(nullable NSRange *)r;
- (NSPoint)locationForGlyphAtIndex:(NSUInteger)i;
- (nullable NSRect *)rectArrayForGlyphRange:(NSRange)r withinSelectedGlyphRange:(NSRange)s inTextContainer:(NSTextContainer *)c rectCount:(NSUInteger *)n;
- (nullable NSRect *)rectArrayForCharacterRange:(NSRange)r withinSelectedCharacterRange:(NSRange)s inTextContainer:(NSTextContainer *)c rectCount:(NSUInteger *)n;
- (NSRect)boundingRectForGlyphRange:(NSRange)r inTextContainer:(NSTextContainer *)c;
- (NSUInteger)glyphIndexForPoint:(NSPoint)p inTextContainer:(NSTextContainer *)c;
- (NSUInteger)glyphIndexForPoint:(NSPoint)p inTextContainer:(NSTextContainer *)c fractionOfDistanceThroughGlyph:(nullable CGFloat *)part;
- (NSUInteger)characterIndexForPoint:(NSPoint)p inTextContainer:(NSTextContainer *)c fractionOfDistanceBetweenInsertionPoints:(nullable CGFloat *)part;
- (void)drawBackgroundForGlyphRange:(NSRange)r atPoint:(NSPoint)p;
- (void)drawGlyphsForGlyphRange:(NSRange)r atPoint:(NSPoint)p;
- (void)addTemporaryAttributes:(NSDictionary<NSString *, id> *)a forCharacterRange:(NSRange)r;
- (void)addTemporaryAttribute:(NSString *)k value:(id)v forCharacterRange:(NSRange)r;
- (void)removeTemporaryAttribute:(NSString *)k forCharacterRange:(NSRange)r;
- (void)setTemporaryAttributes:(nullable NSDictionary<NSString *, id> *)a forCharacterRange:(NSRange)r;
- (NSDictionary<NSString *, id> *)temporaryAttributesAtCharacterIndex:(NSUInteger)i effectiveRange:(nullable NSRange *)r;
- (CGFloat)defaultBaselineOffsetForFont:(NSFont *)f;
@end
@interface NSTextContainer : NSObject <NSCoding>
- (instancetype)initWithSize:(NSSize)s; - (instancetype)initWithContainerSize:(NSSize)s;
@property NSSize size, containerSize;
@property CGFloat lineFragmentPadding;
@property BOOL widthTracksTextView, heightTracksTextView;
@property (assign, nullable) NSTextView *textView;
@property (assign, nullable) NSLayoutManager *layoutManager;
- (void)replaceLayoutManager:(NSLayoutManager *)manager;
@end

@interface NSText : NSView
@property (copy) NSString *string;
@property (assign, nullable) id delegate;
@property (getter=isEditable) BOOL editable;
@property (getter=isSelectable) BOOL selectable;
@property (getter=isRichText) BOOL richText;
@property (getter=isFieldEditor) BOOL fieldEditor;
@property BOOL importsGraphics, usesFontPanel, drawsBackground;
@property (getter=isVerticallyResizable) BOOL verticallyResizable;
@property (getter=isHorizontallyResizable) BOOL horizontallyResizable;
@property (copy, nullable) NSColor *backgroundColor, *textColor;
@property (strong, nullable) NSFont *font;
@property NSTextAlignment alignment;
@property NSSize minSize, maxSize;
// As of the last change or loss of the focus while the user types.
@property NSRange selectedRange;
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s;
- (void)scrollRangeToVisible:(NSRange)r;
- (void)sizeToFit;
- (void)selectAll:(nullable id)s; - (void)copy:(nullable id)s; - (void)cut:(nullable id)s; - (void)paste:(nullable id)s; - (void)delete:(nullable id)s;
@end
@interface NSTextView : NSText
- (void)setNeedsDisplayInRect:(NSRect)rect avoidAdditionalLayout:(BOOL)avoid;
+ (NSScrollView *)scrollableTextView;
- (instancetype)initWithFrame:(NSRect)r textContainer:(nullable NSTextContainer *)c;
@property (readonly, nullable) NSTextStorage *textStorage;
@property (readonly, nullable) NSLayoutManager *layoutManager;
@property (assign, nullable) NSTextContainer *textContainer;
@property NSSize textContainerInset;
@property (readonly) NSPoint textContainerOrigin;
@property (copy) NSDictionary<NSAttributedStringKey, id> *typingAttributes, *linkTextAttributes, *selectedTextAttributes;
@property (copy, nullable) NSColor *insertionPointColor;
@property BOOL allowsUndo, usesFindBar, usesFindPanel, incrementalSearchingEnabled, displaysLinkToolTips;
@property (getter=isAutomaticQuoteSubstitutionEnabled) BOOL automaticQuoteSubstitutionEnabled;
@property (getter=isAutomaticDashSubstitutionEnabled) BOOL automaticDashSubstitutionEnabled;
@property (getter=isAutomaticTextReplacementEnabled) BOOL automaticTextReplacementEnabled;
@property (getter=isAutomaticSpellingCorrectionEnabled) BOOL automaticSpellingCorrectionEnabled;
@property (getter=isAutomaticLinkDetectionEnabled) BOOL automaticLinkDetectionEnabled;
@property (getter=isAutomaticDataDetectionEnabled) BOOL automaticDataDetectionEnabled;
@property (getter=isContinuousSpellCheckingEnabled) BOOL continuousSpellCheckingEnabled;
@property (getter=isGrammarCheckingEnabled) BOOL grammarCheckingEnabled;
- (void)insertText:(id)s; - (void)insertText:(id)s replacementRange:(NSRange)r;
- (BOOL)shouldChangeTextInRange:(NSRange)r replacementString:(nullable NSString *)s;
- (void)didChangeText;
- (nullable NSAttributedString *)attributedSubstringFromRange:(NSRange)r;
- (void)setTextColor:(nullable NSColor *)c range:(NSRange)r; - (void)setFont:(NSFont *)f range:(NSRange)r;
@property (readonly) NSRange rangeForUserCompletion;
- (void)complete:(nullable id)s;
- (nullable NSArray<NSString *> *)completionsForPartialWordRange:(NSRange)r indexOfSelectedItem:(NSInteger *)i;
- (void)insertCompletion:(NSString *)word forPartialWordRange:(NSRange)r movement:(NSInteger)m isFinal:(BOOL)y;
@end
NS_ASSUME_NONNULL_END
