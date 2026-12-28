// What AppKit uses of layers beyond their public interface.
#pragma once
#import <QuartzCore/QuartzCore.h>
@interface CALayer ()
- (void)_setHost:(id)h; // gets `_layerChanged`, not retained
- (void)_displayed; // the contents are new
- (BOOL)_holds:(id)c; // whether these are the contents
- (void)_prepare; // layout and contents of the whole tree
- (BOOL)_empty; // draws nothing
- (void)_drawBack:(CGContextRef)c; // the parts of a layer in its own coordinates
- (void)_drawFront:(CGContextRef)c down:(BOOL)down; // `down`: y grows downwards on the screen
- (BOOL)_copyTo:(uint32_t *)pixels width:(size_t)w height:(size_t)h down:(BOOL)down; // only one picture of just this size
@end
extern BOOL MXESurfaceWait(void *surface); // until the graphics card is done with it
@interface NSObject (LayerHost)
- (void)_layerChanged;
@end
