/* Part of the macOS interface that MXE provides. Written from public
   documentation and from the names that programs use. */
#pragma once
#import <AppKit/NSPanels.h>
NS_ASSUME_NONNULL_BEGIN
@class NSPrintInfo, NSPrintOperation, NSPrintPanel, NSPrinter;
typedef NSString *NSPrintInfoAttributeKey; typedef NSString *NSPrintJobDispositionValue; typedef NSString *NSPrinterPaperName; typedef NSString *NSPrinterTypeName;
APPKIT_EXTERN NSPrintInfoAttributeKey const NSPrintPaperName, NSPrintPaperSize, NSPrintOrientation, NSPrintScalingFactor, NSPrintLeftMargin, NSPrintRightMargin, NSPrintTopMargin, NSPrintBottomMargin, NSPrintHorizontallyCentered, NSPrintVerticallyCentered,
  NSPrintHorizontalPagination, NSPrintVerticalPagination, NSPrintPrinter, NSPrintCopies, NSPrintAllPages, NSPrintFirstPage, NSPrintLastPage, NSPrintMustCollate, NSPrintReversePageOrder, NSPrintJobDisposition, NSPrintJobSavingURL, NSPrintJobSavingFileNameExtensionHidden,
  NSPrintPagesAcross, NSPrintPagesDown, NSPrintTime, NSPrintDetailedErrorReporting, NSPrintFaxNumber, NSPrintPrinterName, NSPrintSelectionOnly, NSPrintHeaderAndFooter;
APPKIT_EXTERN NSPrintJobDispositionValue const NSPrintSpoolJob, NSPrintPreviewJob, NSPrintSaveJob, NSPrintCancelJob;
APPKIT_EXTERN NSExceptionName const NSPrintOperationExistsException;
typedef NS_ENUM(NSInteger, NSPaperOrientation) { NSPaperOrientationPortrait, NSPaperOrientationLandscape };
typedef NS_ENUM(NSUInteger, NSPrintingPaginationMode) { NSPrintingPaginationModeAutomatic, NSPrintingPaginationModeFit, NSPrintingPaginationModeClip };
typedef NS_ENUM(NSInteger, NSPrintingPageOrder) { NSDescendingPageOrder = -1, NSSpecialPageOrder, NSAscendingPageOrder, NSUnknownPageOrder };
typedef NS_ENUM(NSInteger, NSPrintRenderingQuality) { NSPrintRenderingQualityBest, NSPrintRenderingQualityResponsive };
typedef NS_ENUM(NSUInteger, NSPrinterTableStatus) { NSPrinterTableOK, NSPrinterTableNotFound, NSPrinterTableError };
typedef NS_OPTIONS(NSUInteger, NSPrintPanelOptions) { NSPrintPanelShowsCopies = 1, NSPrintPanelShowsPageRange = 2, NSPrintPanelShowsPaperSize = 4, NSPrintPanelShowsOrientation = 8, NSPrintPanelShowsScaling = 16, NSPrintPanelShowsPrintSelection = 32, NSPrintPanelShowsPageSetupAccessory = 256, NSPrintPanelShowsPreview = 1 << 17 };

@interface NSPrinter : NSObject <NSCopying>
@property (class, readonly, copy) NSArray<NSString *> *printerNames; @property (class, readonly, copy) NSArray<NSPrinterTypeName> *printerTypes;
+ (nullable NSPrinter *)printerWithName:(NSString *)n; + (nullable NSPrinter *)printerWithType:(NSPrinterTypeName)t;
@property (readonly, copy) NSString *name; @property (readonly, copy) NSPrinterTypeName type; @property (readonly) NSInteger languageLevel; @property (readonly, copy) NSDictionary *deviceDescription;
- (NSSize)pageSizeForPaper:(NSPrinterPaperName)n;
@end
@interface NSPrintInfo : NSObject <NSCopying, NSCoding>
@property (class, strong) NSPrintInfo *sharedPrintInfo; @property (class, readonly, copy, nullable) NSPrinter *defaultPrinter;
- (instancetype)initWithDictionary:(NSDictionary<NSPrintInfoAttributeKey, id> *)d;
- (NSMutableDictionary<NSPrintInfoAttributeKey, id> *)dictionary; @property (readonly, strong) NSMutableDictionary *printSettings;
@property (copy, nullable) NSPrinterPaperName paperName; @property NSSize paperSize; @property NSPaperOrientation orientation; @property CGFloat scalingFactor, leftMargin, rightMargin, topMargin, bottomMargin;
@property (getter=isHorizontallyCentered) BOOL horizontallyCentered; @property (getter=isVerticallyCentered) BOOL verticallyCentered; @property NSPrintingPaginationMode horizontalPagination, verticalPagination;
@property (copy) NSPrintJobDispositionValue jobDisposition; @property (copy) NSPrinter *printer; @property (readonly) NSRect imageablePageBounds; @property (readonly, copy, nullable) NSString *localizedPaperName; @property (getter=isSelectionOnly) BOOL selectionOnly;
- (void)setUpPrintOperationDefaultValues; - (void *)PMPrintSession; - (void *)PMPageFormat; - (void *)PMPrintSettings; - (void)updateFromPMPageFormat; - (void)updateFromPMPrintSettings;
@end
@protocol NSPrintPanelAccessorizing
- (NSArray<NSDictionary *> *)localizedSummaryItems;
@end
@interface NSPrintPanel : NSObject
+ (NSPrintPanel *)printPanel;
@property (readonly, copy) NSArray<NSViewController *> *accessoryControllers; @property NSPrintPanelOptions options; @property (copy, nullable) NSString *helpAnchor, *jobStyleHint; @property (readonly) NSPrintInfo *printInfo;
- (void)addAccessoryController:(NSViewController *)c; - (void)removeAccessoryController:(NSViewController *)c; - (void)setDefaultButtonTitle:(nullable NSString *)t; - (nullable NSString *)defaultButtonTitle; - (void)updateFromPrintInfo; - (void)finalWritePrintInfo;
- (NSInteger)runModal; - (NSInteger)runModalWithPrintInfo:(NSPrintInfo *)i;
- (void)beginSheetWithPrintInfo:(NSPrintInfo *)i modalForWindow:(NSWindow *)w delegate:(nullable id)d didEndSelector:(nullable SEL)s contextInfo:(nullable void *)c;
@end
@interface NSPageLayout : NSObject
+ (NSPageLayout *)pageLayout;
@property (readonly, copy) NSArray<NSViewController *> *accessoryControllers; @property (readonly) NSPrintInfo *printInfo;
- (void)addAccessoryController:(NSViewController *)c; - (void)removeAccessoryController:(NSViewController *)c; - (NSInteger)runModal; - (NSInteger)runModalWithPrintInfo:(NSPrintInfo *)i;
- (void)beginSheetWithPrintInfo:(NSPrintInfo *)i modalForWindow:(NSWindow *)w delegate:(nullable id)d didEndSelector:(nullable SEL)s contextInfo:(nullable void *)c;
@end
@interface NSPrintOperation : NSObject
+ (NSPrintOperation *)printOperationWithView:(NSView *)v; + (NSPrintOperation *)printOperationWithView:(NSView *)v printInfo:(NSPrintInfo *)i;
+ (NSPrintOperation *)PDFOperationWithView:(NSView *)v insideRect:(NSRect)r toData:(NSMutableData *)d; + (NSPrintOperation *)PDFOperationWithView:(NSView *)v insideRect:(NSRect)r toData:(NSMutableData *)d printInfo:(nullable NSPrintInfo *)i; + (NSPrintOperation *)PDFOperationWithView:(NSView *)v insideRect:(NSRect)r toPath:(NSString *)p printInfo:(nullable NSPrintInfo *)i;
@property (class, strong, nullable) NSPrintOperation *currentOperation;
@property (readonly, strong, nullable) NSView *view; @property (copy) NSPrintInfo *printInfo; @property (strong) NSPrintPanel *printPanel; @property (copy, nullable) NSString *jobTitle; @property BOOL showsPrintPanel, showsProgressPanel, canSpawnSeparateThread; @property NSPrintingPageOrder pageOrder;
@property (readonly, getter=isCopyingOperation) BOOL copyingOperation; @property (readonly) NSRange pageRange; @property (readonly) NSInteger currentPage; @property (readonly, strong, nullable) NSGraphicsContext *context; @property (readonly) NSPrintRenderingQuality preferredRenderingQuality;
- (BOOL)runOperation; - (void)runOperationModalForWindow:(NSWindow *)w delegate:(nullable id)d didRunSelector:(nullable SEL)s contextInfo:(nullable void *)c; - (nullable NSGraphicsContext *)createContext; - (void)destroyContext; - (BOOL)deliverResult; - (void)cleanUpOperation;
@end
@interface NSView (NSPrinting)
- (IBAction)print:(nullable id)s; - (BOOL)knowsPageRange:(NSRangePointer)r; - (NSRect)rectForPage:(NSInteger)n; - (NSPoint)locationOfPrintRect:(NSRect)r; @property (readonly) CGFloat heightAdjustLimit, widthAdjustLimit; @property (readonly, copy) NSString *printJobTitle; @property (readonly, copy) NSAttributedString *pageHeader, *pageFooter;
- (void)adjustPageWidthNew:(CGFloat *)n left:(CGFloat)a right:(CGFloat)b limit:(CGFloat)l; - (void)adjustPageHeightNew:(CGFloat *)n top:(CGFloat)a bottom:(CGFloat)b limit:(CGFloat)l; - (void)drawPageBorderWithSize:(NSSize)s;
- (void)beginDocument; - (void)endDocument; - (void)beginPageInRect:(NSRect)r atPlacement:(NSPoint)p; - (void)endPage;
- (NSData *)dataWithPDFInsideRect:(NSRect)r; - (void)writePDFInsideRect:(NSRect)r toPasteboard:(NSPasteboard *)p;
@end
@interface NSWindow (NSPrinting)
- (IBAction)print:(nullable id)s; - (NSData *)dataWithPDFInsideRect:(NSRect)r;
@end
NS_ASSUME_NONNULL_END
