/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSControls.h>
#import <AppKit/NSServices.h>
@class NSURL;
NS_ASSUME_NONNULL_BEGIN
// How much there is of something.
@interface NSLevelIndicator : NSControl
@property NSLevelIndicatorStyle levelIndicatorStyle;
@property double minValue, maxValue, warningValue, criticalValue;
@property NSInteger numberOfTickMarks, numberOfMajorTickMarks;
@property NSUInteger tickMarkPosition;
@property (getter=isEditable) BOOL editable;
@property (copy, nullable) NSColor *fillColor, *warningFillColor, *criticalFillColor;
@end

// The folders on the way to a file.
typedef NS_ENUM(NSInteger, NSPathStyle) { NSPathStyleStandard, NSPathStylePopUp = 2 };
@interface NSPathControl : NSControl
@property (copy, nullable) NSURL *URL;
@property NSPathStyle pathStyle;
@property (getter=isEditable) BOOL editable;
@property (copy, nullable) NSArray<NSString *> *allowedTypes;
@property (copy, nullable) NSString *placeholderString;
@property (copy, nullable) NSColor *backgroundColor;
@property (assign, nullable) id delegate;
@property (nullable) SEL doubleAction;
@end
@interface NSPathCell : NSActionCell
@property (copy, nullable) NSURL *URL;
@property NSPathStyle pathStyle;
@property (copy, nullable) NSArray<NSString *> *allowedTypes;
@property (copy, nullable) NSString *placeholderString;
@end
@interface NSPathComponentCell : NSTextFieldCell
@property (copy, nullable) NSURL *URL;
@end

// A text field for several words. Its value is their array.
@interface NSTokenField : NSTextField
@property NSUInteger tokenStyle;
@property NSTimeInterval completionDelay;
@property (copy, null_resettable) NSCharacterSet *tokenizingCharacterSet;
+ (NSCharacterSet *)defaultTokenizingCharacterSet;
@end
NS_ASSUME_NONNULL_END
