/* Files and dialogs of documents. A program says how its data looks, these
   methods do the rest. */
#pragma once
#import <AppKit/NSServices.h>
#import <AppKit/NSPanels.h>
NS_ASSUME_NONNULL_BEGIN
typedef NS_ENUM(NSUInteger, NSSaveOperationType) {
  NSSaveOperation = 0, NSSaveAsOperation = 1, NSSaveToOperation = 2,
  NSAutosaveInPlaceOperation = 4, NSAutosaveElsewhereOperation = 3, NSAutosaveAsOperation = 5
};
@interface NSDocument (NSDocumentFiles)
@property (class, readonly) BOOL autosavesInPlace, preservesVersions, autosavesDrafts;
@property (class, readonly, copy) NSArray<NSString *> *readableTypes, *writableTypes;
+ (BOOL)isNativeType:(NSString *)type;
@property (strong, nullable) NSUndoManager *undoManager;
@property BOOL hasUndoManager;
@property (copy, nullable) NSDate *fileModificationDate;
@property (readonly, nullable, strong) NSWindow *windowForSheet;
@property (readonly) BOOL fileNameExtensionWasHiddenInLastRunSavePanel, shouldRunSavePanelWithAccessoryView, keepBackupFile;
@property (readonly, copy, nullable) NSString *fileTypeFromLastRunSavePanel;
- (nullable instancetype)initWithType:(NSString *)type error:(NSError **)error;
- (nullable instancetype)initWithContentsOfURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (BOOL)readFromURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (BOOL)readFromData:(NSData *)data ofType:(NSString *)type error:(NSError **)error;
- (nullable NSData *)dataOfType:(NSString *)type error:(NSError **)error;
- (BOOL)writeToURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (BOOL)writeToURL:(NSURL *)url ofType:(NSString *)type forSaveOperation:(NSSaveOperationType)how originalContentsURL:(nullable NSURL *)old error:(NSError **)error;
- (BOOL)writeSafelyToURL:(NSURL *)url ofType:(NSString *)type forSaveOperation:(NSSaveOperationType)how error:(NSError **)error;
- (BOOL)saveToURL:(NSURL *)url ofType:(NSString *)type forSaveOperation:(NSSaveOperationType)how error:(NSError **)error;
- (void)saveToURL:(NSURL *)url ofType:(NSString *)type forSaveOperation:(NSSaveOperationType)how completionHandler:(void (^)(NSError *_Nullable error))done;
- (void)saveToURL:(NSURL *)url ofType:(NSString *)type forSaveOperation:(NSSaveOperationType)how delegate:(nullable id)d didSaveSelector:(nullable SEL)s contextInfo:(nullable void *)x;
- (BOOL)revertToContentsOfURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (BOOL)prepareSavePanel:(NSSavePanel *)panel;
- (nullable NSString *)fileNameExtensionForType:(NSString *)type saveOperation:(NSSaveOperationType)how;
- (NSArray<NSString *> *)writableTypesForSaveOperation:(NSSaveOperationType)how;
- (void)saveDocument:(nullable id)sender; - (void)saveDocumentAs:(nullable id)sender; - (void)saveDocumentTo:(nullable id)sender; - (void)revertDocumentToSaved:(nullable id)sender;
- (void)saveDocumentWithDelegate:(nullable id)d didSaveSelector:(nullable SEL)s contextInfo:(nullable void *)x;
- (void)runModalSavePanelForSaveOperation:(NSSaveOperationType)how delegate:(nullable id)d didSaveSelector:(nullable SEL)s contextInfo:(nullable void *)x;
- (void)canCloseDocumentWithDelegate:(id)d shouldCloseSelector:(nullable SEL)s contextInfo:(nullable void *)x;
- (void)shouldCloseWindowController:(NSWindowController *)c delegate:(nullable id)d shouldCloseSelector:(nullable SEL)s contextInfo:(nullable void *)x;
- (void)windowControllerWillLoadNib:(NSWindowController *)c; - (void)windowControllerDidLoadNib:(NSWindowController *)c;
- (BOOL)presentError:(NSError *)error; - (NSError *)willPresentError:(NSError *)error;
- (BOOL)validateMenuItem:(NSMenuItem *)item; - (BOOL)validateUserInterfaceItem:(id)item;
@end
/* From the time of file names instead of URLs. Programs still override them. */
@interface NSDocument (NSDocumentOlder)
- (nullable NSString *)fileName; - (void)setFileName:(nullable NSString *)name;
- (nullable NSData *)dataRepresentationOfType:(NSString *)type;
- (BOOL)loadDataRepresentation:(NSData *)data ofType:(NSString *)type;
- (BOOL)readFromFile:(NSString *)name ofType:(NSString *)type;
- (BOOL)writeToFile:(NSString *)name ofType:(NSString *)type;
@end
@interface NSDocumentController (NSDocumentFiles)
@property (readonly, copy, nullable) NSString *defaultType;
@property (readonly, copy) NSArray<NSString *> *documentClassNames;
@property (readonly, strong, nullable) NSDocument *currentDocument;
@property (readonly, copy, nullable) NSString *currentDirectory;
@property (readonly) BOOL hasEditedDocuments;
@property (readonly) NSUInteger maximumRecentDocumentCount;
- (nullable Class)documentClassForType:(NSString *)type;
- (nullable NSString *)displayNameForType:(NSString *)type;
- (nullable NSString *)typeForContentsOfURL:(NSURL *)url error:(NSError **)error;
- (nullable NSString *)typeFromFileExtension:(NSString *)extension;
- (NSArray<NSString *> *)fileExtensionsFromType:(NSString *)type;
- (nullable NSDocument *)documentForWindow:(NSWindow *)window; - (nullable NSDocument *)documentForFileName:(NSString *)name;
- (nullable NSDocument *)makeUntitledDocumentOfType:(NSString *)type error:(NSError **)error;
- (nullable NSDocument *)makeDocumentWithContentsOfURL:(NSURL *)url ofType:(NSString *)type error:(NSError **)error;
- (nullable NSDocument *)openUntitledDocumentAndDisplay:(BOOL)show error:(NSError **)error;
- (nullable id)openUntitledDocumentOfType:(NSString *)type display:(BOOL)show;
- (nullable id)openDocumentWithContentsOfURL:(NSURL *)url display:(BOOL)show error:(NSError **)error;
- (void)openDocumentWithContentsOfURL:(NSURL *)url display:(BOOL)show completionHandler:(void (^)(NSDocument *_Nullable document, BOOL wasOpen, NSError *_Nullable error))done;
- (nullable id)openDocumentWithContentsOfFile:(NSString *)name display:(BOOL)show;
- (nullable NSArray<NSURL *> *)URLsFromRunningOpenPanel;
- (NSInteger)runModalOpenPanel:(NSOpenPanel *)panel forTypes:(nullable NSArray<NSString *> *)types;
- (void)noteNewRecentDocument:(NSDocument *)document;
- (void)newDocument:(nullable id)sender; - (void)openDocument:(nullable id)sender; - (void)saveAllDocuments:(nullable id)sender;
- (void)closeAllDocumentsWithDelegate:(nullable id)d didCloseAllSelector:(nullable SEL)s contextInfo:(nullable void *)x;
- (BOOL)presentError:(NSError *)error; - (NSError *)willPresentError:(NSError *)error;
- (BOOL)validateMenuItem:(NSMenuItem *)item; - (BOOL)validateUserInterfaceItem:(id)item;
@end
@interface NSWindowController (NSWindowControllerDocuments)
@property BOOL shouldCloseDocument;
- (NSString *)windowTitleForDocumentDisplayName:(NSString *)name;
- (void)synchronizeWindowTitleWithDocumentName;
- (void)setDocumentEdited:(BOOL)y;
@end
NS_ASSUME_NONNULL_END
