#pragma once
#import <AppKit/NSViewControllers.h>

NS_ASSUME_NONNULL_BEGIN
@class NSCollectionView, NSCollectionViewItem;
@interface NSIndexPath (NSCollectionView)
+ (instancetype)indexPathForItem:(NSInteger)item inSection:(NSInteger)section;
@property (readonly) NSInteger section, item;
@end

@protocol NSCollectionViewDataSource <NSObject>
@optional
- (NSInteger)numberOfSectionsInCollectionView:(NSCollectionView *)view;
@required
- (NSInteger)collectionView:(NSCollectionView *)view numberOfItemsInSection:(NSInteger)section;
- (NSCollectionViewItem *)collectionView:(NSCollectionView *)view itemForRepresentedObjectAtIndexPath:(NSIndexPath *)path;
@end

@interface NSCollectionViewItem : NSViewController
@property (getter=isSelected) BOOL selected;
@end

// A small, eager grid for collections supplied by a data source.
@interface NSCollectionView : NSView
@property (weak, nullable) id<NSCollectionViewDataSource> dataSource;
@property NSSize minItemSize;
@property (getter=isSelectable) BOOL selectable;
@property BOOL allowsMultipleSelection;
@property (copy) NSSet<NSIndexPath *> *selectionIndexPaths;
@property (readonly) NSInteger numberOfSections;
- (NSInteger)numberOfItemsInSection:(NSInteger)section;
- (nullable NSCollectionViewItem *)itemAtIndexPath:(NSIndexPath *)path;
- (nullable NSIndexPath *)indexPathForItem:(NSCollectionViewItem *)item;
- (nullable NSIndexPath *)indexPathForItemAtPoint:(NSPoint)point;
- (void)reloadData;
@end
NS_ASSUME_NONNULL_END
