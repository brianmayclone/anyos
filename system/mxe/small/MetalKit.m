// MetalKit: a view that a program fills with Metal at a steady pace. The pictures come from the
// layer of the view, everything else that a pass needs is kept here.
#import <AppKit/AppKit.h>
#include <math.h>
typedef struct { double red, green, blue, alpha; } MTLClearColor;
enum { BGRA8 = 80, DEPTH32F = 252, STENCIL8 = 253, DEPTH24_STENCIL8 = 255, DEPTH32F_STENCIL8 = 260, FRAMES = 60, PRIVATE = 2, TARGET = 4, MULTISAMPLE = 4, CLEAR = 2, STORE = 1, RESOLVE = 2, DONT_CARE = 0 };

@protocol MXEMetal
- (id)newTextureWithDescriptor:(id)d; - (id)texture; - (NSUInteger)width; - (NSUInteger)height; - (NSUInteger)sampleCount; - (NSUInteger)pixelFormat;
@end
@interface CAMetalLayer : CALayer
@property (retain) id device; @property NSUInteger pixelFormat; @property BOOL framebufferOnly, presentsWithTransaction; @property CGSize drawableSize; @property CGColorSpaceRef colorspace; - (id)nextDrawable;
@end
@interface MXETextureDescriptor : NSObject
+ (id)texture2DDescriptorWithPixelFormat:(NSUInteger)f width:(NSUInteger)w height:(NSUInteger)h mipmapped:(BOOL)m; @property NSUInteger usage, textureType, sampleCount, storageMode;
@end
@interface MXEAttachment : NSObject
@property (retain) id texture, resolveTexture; @property NSUInteger loadAction, storeAction; @property MTLClearColor clearColor; @property double clearDepth; @property uint32_t clearStencil;
@end
@interface MXEPass : NSObject
+ (id)renderPassDescriptor; @property (readonly) NSArray *colorAttachments; @property (readonly) MXEAttachment *depthAttachment, *stencilAttachment;
@end

@interface MTKView : NSView <NSCoding> { NSTimer *_timer; id _drawable, _pass, _depth, _samples; CGSize _told, _drawableSize; BOOL _drawing; }
@property (nonatomic, retain) id device; @property (nonatomic, assign) id delegate; @property (nonatomic) NSUInteger colorPixelFormat, depthStencilPixelFormat, sampleCount, depthStencilAttachmentTextureUsage, multisampleColorAttachmentTextureUsage, depthStencilStorageMode;
@property (nonatomic) MTLClearColor clearColor; @property (nonatomic) double clearDepth; @property (nonatomic) uint32_t clearStencil; @property (nonatomic) NSInteger preferredFramesPerSecond;
@property (nonatomic, getter=isPaused) BOOL paused; @property (nonatomic) BOOL enableSetNeedsDisplay, autoResizeDrawable, framebufferOnly, presentsWithTransaction; @property (nonatomic) CGSize drawableSize; @property (nonatomic) CGColorSpaceRef colorspace;
- (void)draw; - (void)releaseDrawables;
@end
@interface NSObject (MTKViewDelegate)
- (void)mtkView:(MTKView *)v drawableSizeWillChange:(CGSize)s; - (void)drawInMTKView:(MTKView *)v;
@end

// The timer keeps this, not the view, which ends the timer when it goes.
@interface MXEPace : NSObject { @public MTKView *_view; } @end
@implementation MXEPace
- (void)tick:(NSTimer *)t { NSWindow *w = [_view window]; if ([w isVisible] && ![_view isHiddenOrHasHiddenAncestor]) [_view draw]; }
@end

@implementation MTKView
@synthesize device = _device, delegate = _delegate, colorPixelFormat = _colorPixelFormat, depthStencilPixelFormat = _depthStencilPixelFormat, sampleCount = _sampleCount;
- (void)_begin {
  _colorPixelFormat = BGRA8; _sampleCount = 1; _depthStencilAttachmentTextureUsage = _multisampleColorAttachmentTextureUsage = TARGET; _depthStencilStorageMode = PRIVATE; _clearColor = (MTLClearColor){0, 0, 0, 1}; _clearDepth = 1; _preferredFramesPerSecond = FRAMES; _autoResizeDrawable = _framebufferOnly = YES;
  [self setWantsLayer:YES]; [self _layer].framebufferOnly = YES; [self _pace];
}
- (id)initWithFrame:(NSRect)r device:(id)d { if ((self = [super initWithFrame:r])) { [self _begin]; [self setDevice:d]; } return self; } - (id)initWithFrame:(NSRect)r { return [self initWithFrame:r device:nil]; }
- (id)initWithCoder:(NSCoder *)c { if ((self = [super initWithCoder:c])) [self _begin]; return self; }
- (void)dealloc { [_timer invalidate]; [_timer release]; [self _forget]; [_device release]; CGColorSpaceRelease(_colorspace); [super dealloc]; }
- (CALayer *)makeBackingLayer { return [CAMetalLayer layer]; } - (CAMetalLayer *)_layer { return (CAMetalLayer *)[self layer]; } - (BOOL)wantsUpdateLayer { return YES; } - (BOOL)isOpaque { return YES; }
// Asked by the window for a new picture, also when it shows the view for the first time.
- (void)updateLayer { if (_enableSetNeedsDisplay || _paused) [self draw]; }

- (void)_pace {
  [_timer invalidate]; [_timer release]; _timer = nil; if (_paused || _enableSetNeedsDisplay || _preferredFramesPerSecond < 1) return;
  MXEPace *p = [MXEPace new]; p->_view = self; _timer = [[NSTimer timerWithTimeInterval:1. / _preferredFramesPerSecond target:p selector:@selector(tick:) userInfo:nil repeats:YES] retain]; [p release]; [[NSRunLoop mainRunLoop] addTimer:_timer forMode:NSRunLoopCommonModes];
}
- (void)setPaused:(BOOL)y { if (_paused != y) { _paused = y; [self _pace]; } } - (void)setEnableSetNeedsDisplay:(BOOL)y { if (_enableSetNeedsDisplay != y) { _enableSetNeedsDisplay = y; [self _pace]; } }
- (void)setPreferredFramesPerSecond:(NSInteger)n { if (_preferredFramesPerSecond != n) { _preferredFramesPerSecond = n; [self _pace]; } }

- (void)_forget { [_drawable release]; [_pass release]; [_depth release]; [_samples release]; _drawable = _pass = _depth = _samples = nil; } - (void)releaseDrawables { [self _forget]; }
- (void)setDevice:(id)d { if (d == _device) return; [self _forget]; [d retain]; [_device release]; _device = d; [self _layer].device = d; } - (id)preferredDevice { return _device; }
- (void)setColorPixelFormat:(NSUInteger)f { if (f == _colorPixelFormat) return; _colorPixelFormat = f; [self _forget]; [self _layer].pixelFormat = f; }
- (void)setDepthStencilPixelFormat:(NSUInteger)f { if (f == _depthStencilPixelFormat) return; _depthStencilPixelFormat = f; [self _forget]; } - (void)setSampleCount:(NSUInteger)n { if (n == _sampleCount) return; _sampleCount = MAX(n, 1); [self _forget]; }
- (void)setClearColor:(MTLClearColor)c { _clearColor = c; [_pass release]; _pass = nil; } - (void)setClearDepth:(double)d { _clearDepth = d; [_pass release]; _pass = nil; } - (void)setClearStencil:(uint32_t)s { _clearStencil = s; [_pass release]; _pass = nil; }
- (void)setFramebufferOnly:(BOOL)y { _framebufferOnly = y; [self _forget]; [self _layer].framebufferOnly = y; } - (void)setPresentsWithTransaction:(BOOL)y { _presentsWithTransaction = y; [self _layer].presentsWithTransaction = y; }
- (void)setColorspace:(CGColorSpaceRef)s { CGColorSpaceRetain(s); CGColorSpaceRelease(_colorspace); _colorspace = s; [self _layer].colorspace = s; }

// The size in pixels follows the view until the program sets one.
- (CGSize)preferredDrawableSize { NSSize s = [self bounds].size; CGFloat k = [[self layer] contentsScale]; return CGSizeMake(round(s.width * k), round(s.height * k)); }
- (CGSize)drawableSize { return _autoResizeDrawable ? [self preferredDrawableSize] : _drawableSize; }
- (void)setDrawableSize:(CGSize)s { _drawableSize = s; _autoResizeDrawable = NO; [self _sized]; }
- (void)setAutoResizeDrawable:(BOOL)y { if (!y && _autoResizeDrawable) _drawableSize = [self preferredDrawableSize]; _autoResizeDrawable = y; [self _sized]; }
- (void)_sized {
  CGSize s = [self drawableSize]; if (CGSizeEqualToSize(s, _told)) return; [self _forget]; if ([_delegate respondsToSelector:@selector(mtkView:drawableSizeWillChange:)]) [_delegate mtkView:self drawableSizeWillChange:s]; _told = s; [self _layer].drawableSize = s;
}
- (void)setFrameSize:(NSSize)s { [super setFrameSize:s]; if (_autoResizeDrawable) [self _sized]; } - (void)viewDidMoveToWindow { [super viewDidMoveToWindow]; [self _sized]; }

- (id)_target:(NSUInteger)format usage:(NSUInteger)u mode:(NSUInteger)m {
  id<MXEMetal> t = [_drawable texture]; MXETextureDescriptor *d = [NSClassFromString(@"MTLTextureDescriptor") texture2DDescriptorWithPixelFormat:format width:[t width] height:[t height] mipmapped:NO]; d.usage = u; d.storageMode = m; if (_sampleCount > 1) { d.textureType = MULTISAMPLE; d.sampleCount = _sampleCount; }
  return [_device newTextureWithDescriptor:d];
}
- (id)currentDrawable { if (!_drawable) { [self _sized]; _drawable = [[[self _layer] nextDrawable] retain]; } return _drawable; }
- (id)depthStencilTexture { if (!_depth && _depthStencilPixelFormat && [self currentDrawable]) _depth = [self _target:_depthStencilPixelFormat usage:_depthStencilAttachmentTextureUsage mode:_depthStencilStorageMode]; return _depth; }
- (id)multisampleColorTexture { if (!_samples && _sampleCount > 1 && [self currentDrawable]) _samples = [self _target:_colorPixelFormat usage:_multisampleColorAttachmentTextureUsage mode:PRIVATE]; return _samples; }
- (id)currentRenderPassDescriptor {
  if (_pass) return _pass; id<MXEMetal> d = [self currentDrawable]; if (!d) return nil; MXEPass *p = [NSClassFromString(@"MTLRenderPassDescriptor") renderPassDescriptor]; MXEAttachment *a = [p.colorAttachments objectAtIndexedSubscript:0]; id many = [self multisampleColorTexture];
  a.texture = many ? many : [d texture]; a.resolveTexture = many ? [d texture] : nil; a.loadAction = CLEAR; a.storeAction = many ? RESOLVE : STORE; a.clearColor = _clearColor;
  id depth = [self depthStencilTexture]; NSUInteger f = _depthStencilPixelFormat; if (depth && f != STENCIL8) { MXEAttachment *z = p.depthAttachment; z.texture = depth; z.loadAction = CLEAR; z.storeAction = DONT_CARE; z.clearDepth = _clearDepth; }
  if (depth && (f == STENCIL8 || f == DEPTH24_STENCIL8 || f == DEPTH32F_STENCIL8)) { MXEAttachment *s = p.stencilAttachment; s.texture = depth; s.loadAction = CLEAR; s.storeAction = DONT_CARE; s.clearStencil = _clearStencil; }
  return _pass = [p retain];
}
- (void)drawRect:(NSRect)r { }
- (void)draw {
  if (_drawing) return; _drawing = YES; [self retain];
  @autoreleasepool { [self _sized]; if ([_delegate respondsToSelector:@selector(drawInMTKView:)]) [_delegate drawInMTKView:self]; else [self drawRect:[self bounds]]; [_drawable release]; [_pass release]; _drawable = _pass = nil; }
  _drawing = NO; [self release];
}
@end
