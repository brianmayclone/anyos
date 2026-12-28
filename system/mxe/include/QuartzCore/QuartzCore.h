/* Part of the macOS interface that MXE provides. Written from its public
 * documentation; not copied from an SDK. */
#pragma once
#import <Foundation/Foundation.h>
#include <CoreGraphics/CoreGraphics.h>
NS_ASSUME_NONNULL_BEGIN
typedef struct { CGFloat m11, m12, m13, m14, m21, m22, m23, m24, m31, m32, m33, m34, m41, m42, m43, m44; } CATransform3D;
extern const CATransform3D CATransform3DIdentity;
FOUNDATION_EXPORT CFTimeInterval CACurrentMediaTime(void);
FOUNDATION_EXPORT CATransform3D CATransform3DMakeTranslation(CGFloat x, CGFloat y, CGFloat z), CATransform3DMakeScale(CGFloat x, CGFloat y, CGFloat z), CATransform3DMakeRotation(CGFloat a, CGFloat x, CGFloat y, CGFloat z), CATransform3DConcat(CATransform3D a, CATransform3D b), CATransform3DTranslate(CATransform3D t, CGFloat x, CGFloat y, CGFloat z), CATransform3DScale(CATransform3D t, CGFloat x, CGFloat y, CGFloat z), CATransform3DRotate(CATransform3D t, CGFloat a, CGFloat x, CGFloat y, CGFloat z), CATransform3DMakeAffineTransform(CGAffineTransform t);
FOUNDATION_EXPORT CGAffineTransform CATransform3DGetAffineTransform(CATransform3D t); FOUNDATION_EXPORT bool CATransform3DIsIdentity(CATransform3D t), CATransform3DIsAffine(CATransform3D t), CATransform3DEqualToTransform(CATransform3D a, CATransform3D b);
FOUNDATION_EXPORT NSString *const kCAGravityCenter, *const kCAGravityTop, *const kCAGravityBottom, *const kCAGravityLeft, *const kCAGravityRight, *const kCAGravityTopLeft, *const kCAGravityTopRight, *const kCAGravityBottomLeft, *const kCAGravityBottomRight, *const kCAGravityResize, *const kCAGravityResizeAspect, *const kCAGravityResizeAspectFill;
FOUNDATION_EXPORT NSString *const kCAFillRuleNonZero, *const kCAFillRuleEvenOdd, *const kCAFilterLinear, *const kCAFilterNearest, *const kCAFilterTrilinear;
@class CALayer;
@protocol CAAction
- (void)runActionForKey:(NSString *)k object:(id)o arguments:(nullable NSDictionary *)d;
@end
@protocol CAAnimationDelegate <NSObject>
@optional
- (void)animationDidStart:(id)a; - (void)animationDidStop:(id)a finished:(BOOL)y;
@end
@protocol CALayerDelegate <NSObject>
@optional
- (void)displayLayer:(CALayer *)l; - (void)drawLayer:(CALayer *)l inContext:(CGContextRef)c; - (void)layerWillDraw:(CALayer *)l; - (void)layoutSublayersOfLayer:(CALayer *)l; - (nullable id)actionForLayer:(CALayer *)l forKey:(NSString *)k;
@end
@interface CALayer : NSObject
+ (instancetype)layer; - (instancetype)initWithLayer:(id)l;
@property CGRect bounds, frame, contentsRect, contentsCenter; @property CGPoint position, anchorPoint; @property CGFloat zPosition, contentsScale, cornerRadius, borderWidth, shadowRadius, rasterizationScale; @property CGSize shadowOffset; @property CATransform3D transform, sublayerTransform; @property float opacity, shadowOpacity;
@property (copy, nullable) NSString *contentsFormat; @property unsigned int edgeAntialiasingMask; @property BOOL contentsOpaque; @property (getter=isHidden) BOOL hidden; @property (getter=isOpaque) BOOL opaque; @property (getter=isGeometryFlipped) BOOL geometryFlipped; @property BOOL masksToBounds, needsDisplayOnBoundsChange, drawsAsynchronously, shouldRasterize, doubleSided, allowsEdgeAntialiasing, allowsGroupOpacity; @property unsigned int autoresizingMask, maskedCorners;
@property (strong, nullable) id contents; @property (copy) NSString *contentsGravity, *minificationFilter, *magnificationFilter; @property (copy, nullable) NSString *name; @property (copy, nullable) NSArray *filters, *backgroundFilters; @property (strong, nullable) id compositingFilter, layoutManager; @property (copy, nullable) NSDictionary *actions, *style;
@property (nullable) CGColorRef backgroundColor, borderColor, shadowColor; @property (nullable) CGPathRef shadowPath; @property (weak, nullable) id <CALayerDelegate> delegate;
@property (nullable, readonly) CALayer *superlayer; @property (nullable, copy) NSArray<CALayer *> *sublayers; @property (nullable, strong) CALayer *mask;
- (void)addSublayer:(CALayer *)l; - (void)insertSublayer:(CALayer *)l atIndex:(unsigned)i; - (void)insertSublayer:(CALayer *)l below:(nullable CALayer *)o; - (void)insertSublayer:(CALayer *)l above:(nullable CALayer *)o; - (void)replaceSublayer:(CALayer *)l with:(CALayer *)o; - (void)removeFromSuperlayer;
- (void)setNeedsDisplay; - (void)setNeedsDisplayInRect:(CGRect)r; - (BOOL)needsDisplay; - (void)displayIfNeeded; - (void)display; - (void)drawInContext:(CGContextRef)c; - (void)renderInContext:(CGContextRef)c;
- (void)setNeedsLayout; - (BOOL)needsLayout; - (void)layoutIfNeeded; - (void)layoutSublayers; - (CGAffineTransform)affineTransform; - (void)setAffineTransform:(CGAffineTransform)t; - (BOOL)contentsAreFlipped;
- (void)addAnimation:(id)a forKey:(nullable NSString *)k; - (void)removeAnimationForKey:(NSString *)k; - (void)removeAllAnimations; - (nullable NSArray *)animationKeys; - (nullable id)animationForKey:(NSString *)k; - (nullable id)presentationLayer; - (id)modelLayer;
- (CGPoint)convertPoint:(CGPoint)p fromLayer:(nullable CALayer *)l; - (CGPoint)convertPoint:(CGPoint)p toLayer:(nullable CALayer *)l; - (CGRect)convertRect:(CGRect)r fromLayer:(nullable CALayer *)l; - (CGRect)convertRect:(CGRect)r toLayer:(nullable CALayer *)l; - (BOOL)containsPoint:(CGPoint)p; - (nullable CALayer *)hitTest:(CGPoint)p;
@end
@interface CAShapeLayer : CALayer
@property (nullable) CGPathRef path; @property (nullable) CGColorRef fillColor, strokeColor; @property (copy) NSString *fillRule, *lineCap, *lineJoin; @property CGFloat lineWidth, miterLimit, strokeStart, strokeEnd, lineDashPhase; @property (copy, nullable) NSArray *lineDashPattern;
@end
@interface CAGradientLayer : CALayer
@property (copy, nullable) NSArray *colors, *locations; @property CGPoint startPoint, endPoint; @property (copy) NSString *type;
@end
typedef struct { float minimum, maximum, preferred; } CAFrameRateRange;
@interface CADisplayLink : NSObject
+ (CADisplayLink *)displayLinkWithTarget:(id)t selector:(SEL)s;
- (void)addToRunLoop:(NSRunLoop *)r forMode:(NSRunLoopMode)m; - (void)removeFromRunLoop:(NSRunLoop *)r forMode:(NSRunLoopMode)m; - (void)invalidate;
@property (readonly) CFTimeInterval timestamp, duration, targetTimestamp; @property (getter=isPaused) BOOL paused; @property NSInteger preferredFramesPerSecond; @property CAFrameRateRange preferredFrameRateRange;
@end
@interface CATransformLayer : CALayer
@end
FOUNDATION_EXPORT NSString *const kCAAlignmentNatural, *const kCAAlignmentLeft, *const kCAAlignmentRight, *const kCAAlignmentCenter, *const kCAAlignmentJustified, *const kCATruncationNone, *const kCATruncationStart, *const kCATruncationEnd, *const kCATruncationMiddle;
@interface CATextLayer : CALayer
@property (copy, nullable) id string; @property (nullable) CFTypeRef font; @property CGFloat fontSize; @property (nullable) CGColorRef foregroundColor; @property (getter=isWrapped) BOOL wrapped; @property (copy) NSString *truncationMode, *alignmentMode; @property BOOL allowsFontSubpixelQuantization;
@end
NS_ASSUME_NONNULL_END
