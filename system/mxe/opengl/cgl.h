// What AppKit and CoreGraphics' OpenGL know of a context. The drawing is done
// by the host with Mesa, into memory that belongs to the context.
#pragma once
#include <stdbool.h>
#include <stdint.h>
typedef struct _CGLContextObject *CGLContextObj;
typedef struct _CGLPixelFormatObject *CGLPixelFormatObj;
typedef int32_t CGLError;
CGLError CGLChoosePixelFormat(const int32_t *attributes, CGLPixelFormatObj *out, int32_t *screens);
CGLError CGLDescribePixelFormat(CGLPixelFormatObj p, int32_t screen, int32_t attribute, int32_t *out);
CGLPixelFormatObj CGLRetainPixelFormat(CGLPixelFormatObj p);
void CGLReleasePixelFormat(CGLPixelFormatObj p);
CGLError CGLCreateContext(CGLPixelFormatObj p, CGLContextObj share, CGLContextObj *out);
CGLContextObj CGLRetainContext(CGLContextObj c);
void CGLReleaseContext(CGLContextObj c);
CGLPixelFormatObj CGLGetPixelFormat(CGLContextObj c);
CGLContextObj CGLGetCurrentContext(void);
CGLError CGLSetCurrentContext(CGLContextObj c);
CGLError CGLFlushDrawable(CGLContextObj c);
CGLError CGLSetParameter(CGLContextObj c, int32_t what, const int32_t *v);
CGLError CGLGetParameter(CGLContextObj c, int32_t what, int32_t *v);
// Where a finished picture goes: rows from the top, 0xAARRGGBB. A width of 0 takes the drawable away.
void MXEGLDrawable(CGLContextObj c, int width, int height, void (*present)(void *info, const uint32_t *pixels, int width, int height), void *info);
void *MXEGLOwner(CGLContextObj c);
void MXEGLSetOwner(CGLContextObj c, void *owner);
