// SPDX-License-Identifier: MIT
// Build on Linux: cc -O2 linux_glx_gpu.c -lGL -lX11 -o glxgpu
// Install as /opt/glxgpu in the LXE rootfs with libgl1 and libglx-mesa0.
#define _POSIX_C_SOURCE 200809L
#include <GL/glx.h>
#include <X11/keysym.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { WIDTH = 448, HEIGHT = 256 };

static void require(int ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "GLXGPU_ERROR %s\n", what);
        exit(1);
    }
}

static int xerror(Display *dpy, XErrorEvent *event) {
    (void)dpy;
    fprintf(stderr, "GLXGPU_ERROR X error=%u request=%u minor=%u\n",
            event->error_code, event->request_code, event->minor_code);
    exit(2);
}

static void pixel(int x, int y, int r, int g, int b) {
    GLubyte rgba[4] = {0};
    glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, rgba);
    GLenum error = glGetError();
    printf("GLXGPU read %d %d = %u %u %u %u error=%x\n",
           x, y, rgba[0], rgba[1], rgba[2], rgba[3], error);
    require(error == GL_NO_ERROR, "glReadPixels");
    require(abs(rgba[0] - r) <= 4 && abs(rgba[1] - g) <= 4 &&
            abs(rgba[2] - b) <= 4, "unexpected back-buffer pixel");
}

static const unsigned char background[][3] = {{18, 46, 87}, {153, 54, 24}};
static void draw(int i) {
    const unsigned char *bg = background[i];
    glClearColor(bg[0]/255.f, bg[1]/255.f, bg[2]/255.f, 1.f);
    glClear(GL_COLOR_BUFFER_BIT);
    glBegin(GL_TRIANGLES);
    glColor3f(1, 0, 0); glVertex2f(-0.75f, -0.75f);
    glColor3f(0, 1, 0); glVertex2f( 0.75f, -0.75f);
    glColor3f(0, 0, 1); glVertex2f( 0.00f,  0.75f);
    glEnd();
}

static void frame(Display *dpy, Window window, int i) {
    draw(i);
    require(glGetError() == GL_NO_ERROR, "triangle");
    // OpenGL uses the bottom-left origin. These sample positions are
    // inside the triangle at known barycentric weights.
    pixel(16, 16, background[i][0], background[i][1], background[i][2]);
    pixel(112, 64, 191, 21, 43);
    pixel(336, 64, 21, 191, 43);
    pixel(224, 192, 21, 21, 213);
    pixel(224, 96, 85, 85, 85);
    glXSwapBuffers(dpy, window);
    XSync(dpy, False);
    printf("GLXGPU frame=%d\n", i);
}

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    const char *indirect = getenv("LIBGL_ALWAYS_INDIRECT");
    require(indirect && !strcmp(indirect, "1"), "launch via lxe gui --indirect");
    Display *dpy = XOpenDisplay(NULL);
    require(dpy != NULL, "XOpenDisplay");
    XSetErrorHandler(xerror);
    const int screen = DefaultScreen(dpy);
    int attrs[] = { GLX_RGBA, GLX_DOUBLEBUFFER, GLX_RED_SIZE, 8,
                    GLX_GREEN_SIZE, 8, GLX_BLUE_SIZE, 8, None };
    XVisualInfo *visual = glXChooseVisual(dpy, screen, attrs);
    require(visual != NULL, "glXChooseVisual");
    Window root = RootWindow(dpy, screen);
    XSetWindowAttributes wa = {0};
    wa.event_mask = KeyPressMask | StructureNotifyMask;
    unsigned long mask = CWEventMask;
    if (visual->visual != DefaultVisual(dpy, screen)) {
        wa.colormap = XCreateColormap(dpy, root, visual->visual, AllocNone);
        mask |= CWColormap;
    }
    Window window = XCreateWindow(dpy, root, 0, 0, WIDTH, HEIGHT, 0, visual->depth,
                                  InputOutput, visual->visual, mask, &wa);
    XStoreName(dpy, window, "LXE GLX Triangle");
    XMapWindow(dpy, window);
    XSync(dpy, False);
    GLXContext context = glXCreateContext(dpy, visual, NULL, True);
    require(context != NULL, "glXCreateContext");
    require(glXMakeCurrent(dpy, window, context), "glXMakeCurrent");
    require(!glXIsDirect(dpy, context), "direct context");
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    const char *vendor = (const char *)glGetString(GL_VENDOR);
    require(renderer && vendor, "glGetString");
    printf("GLXGPU indirect vendor=%s renderer=%s\n", vendor, renderer);
    require(!strcmp(vendor, "anyOS") && strstr(renderer, "anyOS virgl"), "renderer");
    for (int i = 0; i < 2; ++i) {
        frame(dpy, window, i);
        XEvent e;
        do {
            XNextEvent(dpy, &e);
        } while (e.type != KeyPress || XLookupKeysym(&e.xkey, 0) != XK_space);
    }
    // Measure submitted swaps with driver readback, not monitor refreshes.
    struct timespec start, end;
    require(!clock_gettime(CLOCK_MONOTONIC, &start), "start clock");
    for (int n = 0; n < 120; n++) {
        draw(n % 2);
        glXSwapBuffers(dpy, window);
    }
    XSync(dpy, False);
    require(!clock_gettime(CLOCK_MONOTONIC, &end), "end clock");
    require(glGetError() == GL_NO_ERROR, "swap sequence");
    printf("GLXGPU swaps=120 elapsed_ms=%ld\n",
           (long)(end.tv_sec - start.tv_sec) * 1000 + (end.tv_nsec - start.tv_nsec) / 1000000);
    // The swap-only path must also populate the visible backing store.
    XImage *front = XGetImage(dpy, window, 16, 16, 1, 1, AllPlanes, ZPixmap);
    require(front && (XGetPixel(front, 0, 0) & 0xffffff) == 0x993618,
            "final X11 front buffer");
    XDestroyImage(front);
    require(glXMakeCurrent(dpy, None, NULL), "release context");
    glXDestroyContext(dpy, context);
    XDestroyWindow(dpy, window);
    if (wa.colormap) XFreeColormap(dpy, wa.colormap);
    XFree(visual);
    XCloseDisplay(dpy);
    puts("GLXGPU_OK");
    return 0;
}
