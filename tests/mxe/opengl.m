// OpenGL: contexts of both kinds, shaders, textures, views. `opengl show` keeps
// a window with a triangle open.
#import <AppKit/AppKit.h>
#include <dlfcn.h>
#include <IOSurface/IOSurface.h>
#include <stdio.h>
#include <string.h>

static int checks, failures;
#define CHECK(x) do { checks++; if (!(x)) { failures++; printf("opengl: line %d: %s\n", __LINE__, #x); } } while (0)
typedef unsigned E; typedef int I; typedef float F;
extern void glClearColor(F, F, F, F), glClear(E), glViewport(I, I, I, I), glReadPixels(I, I, I, I, E, E, void *), glGenTextures(I, E *), glBindTexture(E, E), glTexImage2D(E, I, I, I, I, I, E, E, const void *), glTexSubImage3D(E, I, I, I, I, I, I, I, E, E, const void *), glTexImage3D(E, I, I, I, I, I, I, E, E, const void *), glGetTexImage(E, I, E, E, void *), glTexParameteri(E, E, I), glGenFramebuffers(I, E *), glBindFramebuffer(E, E), glFramebufferTexture2D(E, E, E, E, I), glBlitFramebuffer(I, I, I, I, I, I, I, I, E, E), glGenBuffers(I, E *), glBindBuffer(E, E), glBufferData(E, long, const void *, E), glGenVertexArrays(I, E *), glBindVertexArray(E), glGenVertexArraysAPPLE(I, E *), glEnableVertexAttribArray(E), glVertexAttribPointer(E, I, E, unsigned char, I, const void *), glDrawArrays(E, I, I), glUseProgram(E), glShaderSource(E, I, const char *const *, const I *), glCompileShader(E), glGetShaderiv(E, E, I *), glGetShaderInfoLog(E, I, I *, char *), glAttachShader(E, E), glLinkProgram(E), glGetProgramiv(E, E, I *), glUniform4f(I, F, F, F, F), glBegin(E), glEnd(void), glVertex2f(F, F), glColor3f(F, F, F), glMatrixMode(E), glLoadIdentity(void), glOrtho(double, double, double, double, double, double), glGetIntegerv(E, I *), glFlush(void);
extern E glCreateShader(E), glCreateProgram(void), glGetError(void), glCheckFramebufferStatus(E); extern I glGetUniformLocation(E, const char *); extern const unsigned char *glGetString(E), *glGetStringi(E, E);
extern void *CGLGetCurrentContext(void); extern int CGLFlushDrawable(void *);

@interface NSOpenGLPixelFormat : NSObject
- (id)initWithAttributes:(const unsigned *)a; - (void)getValues:(int *)v forAttribute:(unsigned)a forVirtualScreen:(int)s;
@end
@interface NSOpenGLContext : NSObject
- (id)initWithFormat:(NSOpenGLPixelFormat *)f shareContext:(NSOpenGLContext *)s; - (void)makeCurrentContext; - (void)flushBuffer; - (void *)CGLContextObj; + (NSOpenGLContext *)currentContext; + (void)clearCurrentContext; - (void)getValues:(int *)v forParameter:(int)p; - (NSView *)view;
@end
@interface NSOpenGLView : NSView
- (id)initWithFrame:(NSRect)r pixelFormat:(NSOpenGLPixelFormat *)f; - (NSOpenGLContext *)openGLContext; - (void)prepareOpenGL; - (void)reshape;
@end

static E pixel(I x, I y) { E p = 0; glReadPixels(x, y, 1, 1, 0x1908, 0x1401, &p); return p; }
static BOOL near(E p, int r, int g, int b) { return abs((int)(p & 255) - r) < 4 && abs((int)(p >> 8 & 255) - g) < 4 && abs((int)(p >> 16 & 255) - b) < 4; }
static E target(I w, I h) { E t, f; glGenTextures(1, &t); glBindTexture(0x0DE1, t); glTexImage2D(0x0DE1, 0, 0x8058, w, h, 0, 0x1908, 0x1401, NULL); glTexParameteri(0x0DE1, 0x2801, 0x2600); glGenFramebuffers(1, &f); glBindFramebuffer(0x8D40, f); glFramebufferTexture2D(0x8D40, 0x8CE0, 0x0DE1, t, 0); CHECK(glCheckFramebufferStatus(0x8D40) == 0x8CD5); glViewport(0, 0, w, h); return f; }
static E shader(E kind, const char *text) { E s = glCreateShader(kind); glShaderSource(s, 1, &text, NULL); glCompileShader(s); I ok = 0; glGetShaderiv(s, 0x8B81, &ok); if (!ok) { char l[500] = ""; glGetShaderInfoLog(s, 500, NULL, l); printf("opengl: %s\n", l); } CHECK(ok); return s; }
static E program(const char *v, const char *f) { E p = glCreateProgram(); glAttachShader(p, shader(0x8B31, v)); glAttachShader(p, shader(0x8B30, f)); glLinkProgram(p); I ok = 0; glGetProgramiv(p, 0x8B82, &ok); CHECK(ok); return p; }
static void triangle(E p) { static const F at[] = {-1, -1, 3, -1, -1, 3}; E b; glGenBuffers(1, &b); glBindBuffer(0x8892, b); glBufferData(0x8892, sizeof at, at, 0x88E4); glEnableVertexAttribArray(0); glVertexAttribPointer(0, 2, 0x1406, 0, 0, NULL); glUseProgram(p); glDrawArrays(4, 0, 3); }

extern int CGLTexImageIOSurface2D(void *, E, E, I, I, E, E, IOSurfaceRef, E);
extern void glFlush(void), glDeleteTextures(I, const E *), glDeleteFramebuffers(I, const E *);
// A texture with the memory of a surface: what is drawn shows there after a flush.
static void surfaces(void) {
  IOSurfaceRef s = IOSurfaceCreate((__bridge CFDictionaryRef)@{(id)kIOSurfaceWidth: @20, (id)kIOSurfaceHeight: @10, (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfacePixelFormat: @((unsigned)'BGRA')});
  E t, f, *pixels = IOSurfaceGetBaseAddress(s);
  size_t row = IOSurfaceGetBytesPerRow(s) / 4;
  pixels[0] = 0xff0000ff;
  glGenTextures(1, &t);
  glBindTexture(0x84F5, t);
  CHECK(!CGLTexImageIOSurface2D(CGLGetCurrentContext(), 0x84F5, 0x8058, 20, 10, 0x80E1, 0x8367, s, 0));
  glGenFramebuffers(1, &f);
  glBindFramebuffer(0x8D40, f);
  glFramebufferTexture2D(0x8D40, 0x8CE0, 0x84F5, t, 0);
  CHECK(glCheckFramebufferStatus(0x8D40) == 0x8CD5);
  CHECK(near(pixel(0, 0), 0, 0, 255));
  uint32_t seed = IOSurfaceGetSeed(s);
  glClearColor(1, .5f, 0, 1);
  glClear(0x4000);
  glFlush();
  CHECK(pixels[0] == 0xffff8000 && pixels[9 * row + 19] == 0xffff8000);
  CHECK(IOSurfaceGetSeed(s) != seed);
  // Also when the program has left the framebuffer before.
  glClearColor(0, 1, 0, 1);
  glClear(0x4000);
  glBindFramebuffer(0x8D40, 0);
  CHECK(pixels[0] == 0xffff8000);
  glFlush();
  CHECK(pixels[3 * row + 7] == 0xff00ff00);
  glDeleteTextures(1, &t);
  glDeleteFramebuffers(1, &f);
  CHECK(!glGetError());
  CFRelease(s);
}

@interface Picture : NSOpenGLView { @public int prepared, shaped, drawn; }
@end
@implementation Picture
- (void)prepareOpenGL { prepared++; } - (void)reshape { shaped++; }
- (void)drawRect:(NSRect)r {
  drawn++; I v[4]; glGetIntegerv(0x0BA2, v); glClearColor(.1f, .2f, .4f, 1); glClear(0x4000); glMatrixMode(0x1701); glLoadIdentity(); glOrtho(0, 1, 0, 1, -1, 1); glBegin(4); glColor3f(1, 0, 0); glVertex2f(.1f, .1f); glColor3f(0, 1, 0); glVertex2f(.9f, .1f); glColor3f(0, 0, 1); glVertex2f(.5f, .9f); glEnd(); if (drawn == 1) { CHECK(near(pixel(v[2] / 2, v[3] - 1), 26, 51, 102)); CHECK(!near(pixel(v[2] / 2, v[3] / 2), 26, 51, 102)); } [[self openGLContext] flushBuffer];
}
@end

// A picture of a film as a texture. Its rows are longer than its pixels need.
extern int CVPixelBufferCreateWithBytes(CFAllocatorRef, size_t, size_t, uint32_t, void *, size_t, void (*)(void *, const void *), void *, CFDictionaryRef, CFTypeRef *);
extern int CVOpenGLTextureCacheCreate(CFAllocatorRef, CFDictionaryRef, void *, void *, CFDictionaryRef, CFTypeRef *), CVOpenGLTextureCacheCreateTextureFromImage(CFAllocatorRef, CFTypeRef, CFTypeRef, CFDictionaryRef, CFTypeRef *);
extern unsigned CVOpenGLTextureGetName(CFTypeRef), CVOpenGLTextureGetTarget(CFTypeRef); extern void CVOpenGLTextureRelease(CFTypeRef), CVOpenGLTextureCacheRelease(CFTypeRef);
extern void glPixelStorei(unsigned, int), glGetTexImage(unsigned, int, unsigned, unsigned, void *); extern unsigned char glIsTexture(unsigned);
@interface NSOpenGLPixelFormat (Pictures)
- (void *)CGLPixelFormatObj;
@end
static void pictures(NSOpenGLContext *c, NSOpenGLPixelFormat *f) {
  static uint32_t from[3][8], to[3][5]; for (int y = 0; y < 3; y++) for (int x = 0; x < 8; x++) from[y][x] = 0xff000000u | (unsigned)(y << 16 | x << 8 | 7);
  CFTypeRef cache = NULL, image = NULL, t = NULL; int row = 0, bound = 1;
  CHECK(!CVOpenGLTextureCacheCreate(NULL, NULL, [c CGLContextObj], [f CGLPixelFormatObj], NULL, &cache) && cache);
  CHECK(!CVPixelBufferCreateWithBytes(NULL, 5, 3, 'BGRA', from, sizeof from[0], NULL, NULL, NULL, &image) && image);
  glPixelStorei(0x0CF2, 3); [NSOpenGLContext clearCurrentContext];
  CHECK(!CVOpenGLTextureCacheCreateTextureFromImage(NULL, cache, image, NULL, &t) && t); CHECK(![NSOpenGLContext currentContext]);
  [c makeCurrentContext]; glGetIntegerv(0x0CF2, &row); glGetIntegerv(0x84F6, &bound); CHECK(row == 3 && bound == 0); glPixelStorei(0x0CF2, 0);
  unsigned n = CVOpenGLTextureGetName(t); CHECK(n && CVOpenGLTextureGetTarget(t) == 0x84F5); glBindTexture(0x84F5, n); glGetTexImage(0x84F5, 0, 0x80E1, 0x8367, to); glBindTexture(0x84F5, 0);
  bool same = true; for (int y = 0; y < 3; y++) for (int x = 0; x < 5; x++) same &= to[y][x] == from[y][x]; CHECK(same);
  CVOpenGLTextureRelease(t); CHECK(!glIsTexture(n)); CHECK([NSOpenGLContext currentContext] == c); CFRelease(image); CVOpenGLTextureCacheRelease(cache);
}

int main(int argc, char **argv) {
  @autoreleasepool {
    [NSApplication sharedApplication]; unsigned old[] = {5, 73, 8, 24, 12, 24, 0}, core[] = {5, 99, 0x3200, 0}; NSOpenGLPixelFormat *f = [[NSOpenGLPixelFormat alloc] initWithAttributes:old], *g = [[NSOpenGLPixelFormat alloc] initWithAttributes:core]; CHECK(f && g); int n = 0; [f getValues:&n forAttribute:12 forVirtualScreen:0]; CHECK(n == 24);
    NSOpenGLContext *a = [[NSOpenGLContext alloc] initWithFormat:f shareContext:nil]; if (!a) { printf("opengl: no context\n"); return 1; } [a makeCurrentContext]; CHECK([NSOpenGLContext currentContext] == a && CGLGetCurrentContext() == a.CGLContextObj); printf("opengl: %s, %s\n", glGetString(0x1F01), glGetString(0x1F02));
    // The fixed functions, and a shader as programs for macOS have them.
    E one = target(64, 64); glClearColor(1, 0, 0, 1); glClear(0x4000); CHECK(near(pixel(5, 5), 255, 0, 0)); glMatrixMode(0x1701); glLoadIdentity(); glColor3f(0, 1, 0); glBegin(4); glVertex2f(-1, -1); glVertex2f(1, -1); glVertex2f(-1, 1); glEnd(); CHECK(near(pixel(5, 5), 0, 255, 0) && near(pixel(60, 60), 255, 0, 0));
    E p = program("#version 120\nattribute vec4 at; void main() { gl_Position = at; }", "#version 120\nuniform vec4 colour; void main() { gl_FragColor = colour; }"); glUseProgram(p); glUniform4f(glGetUniformLocation(p, "colour"), 0, .5f, 1, 1); triangle(p); CHECK(near(pixel(60, 60), 0, 128, 255));
    // More arguments than there are registers.
    E two = target(32, 32); glBindFramebuffer(0x8CA8, one); glBindFramebuffer(0x8CA9, two); glBlitFramebuffer(0, 0, 64, 64, 0, 0, 32, 32, 0x4000, 0x2600); glBindFramebuffer(0x8D40, two); CHECK(near(pixel(30, 30), 0, 128, 255)); CHECK(!glGetError());
    E deep; glGenTextures(1, &deep); glBindTexture(0x806F, deep); E cube[8] = {0}, back[8] = {0}, some = 0xff030201; glTexImage3D(0x806F, 0, 0x8058, 2, 2, 2, 0, 0x1908, 0x1401, cube); glTexSubImage3D(0x806F, 0, 1, 1, 1, 1, 1, 1, 0x1908, 0x1401, &some); glGetTexImage(0x806F, 0, 0x1908, 0x1401, back); CHECK(back[7] == some && !back[0]); CHECK(!glGetError());
    E names[2] = {0}; glGenVertexArraysAPPLE(1, names); CHECK(names[0]); void (*found)(I, E *) = (void (*)(I, E *))dlsym(RTLD_DEFAULT, "glGenTextures"); CHECK(found); found(1, names); CHECK(names[0]);
    // Another context sees the textures of the one it shares with, not its state.
    NSOpenGLContext *b = [[NSOpenGLContext alloc] initWithFormat:f shareContext:a]; [b makeCurrentContext]; I bound = 1; glGetIntegerv(0x806A, &bound); CHECK(bound == 0); glBindTexture(0x806F, deep); memset(back, 0, sizeof back); glGetTexImage(0x806F, 0, 0x1908, 0x1401, back); CHECK(back[7] == some);
    NSOpenGLContext *c = [[NSOpenGLContext alloc] initWithFormat:g shareContext:nil]; CHECK(c); [c makeCurrentContext]; I major = 0; glGetIntegerv(0x821B, &major); CHECK(major >= 3); CHECK(glGetStringi(0x1F03, 0)); target(16, 16); E array; glGenVertexArrays(1, &array); glBindVertexArray(array);
    triangle(program("#version 150\nin vec4 at; out vec2 p; void main() { gl_Position = at; p = at.xy; }", "#version 150\nin vec2 p; out vec4 colour; void main() { colour = vec4(p * .5 + .5, 0, 1); }")); E q = pixel(8, 8); CHECK(near(q, 136, 136, 0)); CHECK(!glGetError());
    surfaces();
    [a makeCurrentContext]; pictures(a, f); [c makeCurrentContext];
    __block BOOL fine = NO; NSThread *t = [[NSThread alloc] initWithBlock:^{ BOOL empty = ![NSOpenGLContext currentContext]; NSOpenGLContext *d = [[NSOpenGLContext alloc] initWithFormat:f shareContext:nil]; [d makeCurrentContext]; target(8, 8); glClearColor(0, 0, 1, 1); glClear(0x4000); fine = empty && near(pixel(1, 1), 0, 0, 255); [NSOpenGLContext clearCurrentContext]; }]; t.stackSize = 1 << 20; [t start]; while (!t.finished) usleep(1000); CHECK(fine); CHECK([NSOpenGLContext currentContext] == c); [NSOpenGLContext clearCurrentContext]; CHECK(!CGLGetCurrentContext());
    NSWindow *w = [[NSWindow alloc] initWithContentRect:NSMakeRect(200, 200, 320, 240) styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskResizable backing:NSBackingStoreBuffered defer:NO]; w.title = @"OpenGL"; Picture *v = [[Picture alloc] initWithFrame:NSMakeRect(0, 0, 320, 240) pixelFormat:f]; w.contentView = v; [w makeKeyAndOrderFront:nil];
    [NSTimer scheduledTimerWithTimeInterval:.5 repeats:NO block:^(NSTimer *x) { CHECK(v->prepared == 1 && v->shaped >= 1 && v->drawn >= 1); CHECK([v.openGLContext view] == v); int before = v->shaped; [w setContentSize:NSMakeSize(400, 300)]; CHECK(v->shaped > before); }];
    [NSTimer scheduledTimerWithTimeInterval:1 repeats:NO block:^(NSTimer *x) { [v.openGLContext makeCurrentContext]; int size[4] = {0}; glGetIntegerv(0x0BA2, size); CHECK(size[2] == 400 || size[2] == 320); printf("opengl: %d checks, %d failures\n", checks, failures); fflush(stdout); if (argc < 2 || strcmp(argv[1], "show")) exit(failures != 0); }];
    [NSApp run];
  }
}
