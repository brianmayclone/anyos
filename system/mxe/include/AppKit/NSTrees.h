/* Part of the macOS interface that MXE provides. Written from the public
   documentation. */
#pragma once
#import <AppKit/NSLayouts.h>
NS_ASSUME_NONNULL_BEGIN
@interface NSTreeNode : NSObject
+ (instancetype)treeNodeWithRepresentedObject:(nullable id)o;
- (instancetype)initWithRepresentedObject:(nullable id)o;
@property (nullable, readonly, strong) id representedObject;
@property (readonly, copy) NSIndexPath *indexPath;
@property (getter=isLeaf, readonly) BOOL leaf;
@property (nullable, readonly, copy) NSArray<NSTreeNode *> *childNodes;
@property (readonly, strong) NSMutableArray<NSTreeNode *> *mutableChildNodes;
@property (nullable, readonly, assign) NSTreeNode *parentNode;
- (nullable NSTreeNode *)descendantNodeAtIndexPath:(NSIndexPath *)p;
- (void)sortWithSortDescriptors:(NSArray<NSSortDescriptor *> *)order recursively:(BOOL)y;
@end
@interface NSTreeController : NSObjectController
@property (nullable, copy) NSString *childrenKeyPath, *countKeyPath, *leafKeyPath;
@property (readonly, strong) NSTreeNode *arrangedObjects;
@property (nullable, copy) NSArray<NSSortDescriptor *> *sortDescriptors;
@property BOOL avoidsEmptySelection, preservesSelection, selectsInsertedObjects;
@property (readonly, copy) NSArray<NSIndexPath *> *selectionIndexPaths;
@property (nullable, readonly, copy) NSIndexPath *selectionIndexPath;
@property (readonly, copy) NSArray<NSTreeNode *> *selectedNodes;
@property (readonly) BOOL canInsert, canInsertChild, canAddChild;
- (void)rearrangeObjects;
- (BOOL)setSelectionIndexPaths:(NSArray<NSIndexPath *> *)all; - (BOOL)setSelectionIndexPath:(nullable NSIndexPath *)p;
- (BOOL)addSelectionIndexPaths:(NSArray<NSIndexPath *> *)all; - (BOOL)removeSelectionIndexPaths:(NSArray<NSIndexPath *> *)all;
- (void)insertObject:(nullable id)o atArrangedObjectIndexPath:(NSIndexPath *)p;
- (void)insertObjects:(NSArray *)all atArrangedObjectIndexPaths:(NSArray<NSIndexPath *> *)places;
- (void)removeObjectAtArrangedObjectIndexPath:(NSIndexPath *)p; - (void)removeObjectsAtArrangedObjectIndexPaths:(NSArray<NSIndexPath *> *)all;
- (void)moveNode:(NSTreeNode *)n toIndexPath:(NSIndexPath *)p; - (void)moveNodes:(NSArray<NSTreeNode *> *)all toIndexPath:(NSIndexPath *)p;
- (IBAction)addChild:(nullable id)sender; - (IBAction)insert:(nullable id)sender; - (IBAction)insertChild:(nullable id)sender;
@end
NS_ASSUME_NONNULL_END
