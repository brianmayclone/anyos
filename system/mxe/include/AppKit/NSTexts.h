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
@protocol NSTextStorageDelegate <NSObject>
@end

// The text of a text view. Changes appear there by themselves.
@interface NSTextStorage : NSMutableAttributedString
@property (readonly, copy) NSArray<NSLayoutManager *> *layoutManagers;
@property (assign, nullable) id<NSTextStorageDelegate> delegate;
@property (strong, nullable) NSFont *font;
@property (copy, nullable) NSColor *foregroundColor;
- (void)addLayoutManager:(NSLayoutManager *)m; - (void)removeLayoutManager:(NSLayoutManager *)m;
@end
@interface NSLayoutManager : NSObject <NSCoding>
@property (assign, nullable) NSTextStorage *textStorage;
@property (readonly) NSArray<NSTextContainer *> *textContainers;
@property (assign, nullable) id delegate;
- (void)addTextContainer:(NSTextContainer *)c;
- (void)ensureLayoutForTextContainer:(NSTextContainer *)c;
- (NSRect)usedRectForTextContainer:(NSTextContainer *)c;
- (CGFloat)defaultLineHeightForFont:(NSFont *)f;
@end
@interface NSTextContainer : NSObject <NSCoding>
- (instancetype)initWithSize:(NSSize)s; - (instancetype)initWithContainerSize:(NSSize)s;
@property NSSize size, containerSize;
@property CGFloat lineFragmentPadding;
@property BOOL widthTracksTextView, heightTracksTextView;
@property (assign, nullable) NSTextView *textView;
@property (assign, nullable) NSLayoutManager *layoutManager;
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
+ (NSScrollView *)scrollableTextView;
- (instancetype)initWithFrame:(NSRect)r textContainer:(nullable NSTextContainer *)c;
@property (readonly, nullable) NSTextStorage *textStorage;
@property (readonly, nullable) NSLayoutManager *layoutManager;
@property (assign, nullable) NSTextContainer *textContainer;
@property NSSize textContainerInset;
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
@end
NS_ASSUME_NONNULL_END
