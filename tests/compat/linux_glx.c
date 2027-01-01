// SPDX-License-Identifier: MIT
// A Linux Xlib/GLX client. The host only compiles this program.
#include <GL/glx.h>
#include <X11/keysym.h>
#include <X11/Xutil.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { WIDTH = 448, HEIGHT = 256 };

static int xerror(Display *dpy, XErrorEvent *event) {
    (void)dpy;
    fprintf(stderr, "LXE_GLX_ERROR X error=%u request=%u minor=%u resource=%lu\n",
            event->error_code, event->request_code, event->minor_code, event->resourceid);
    exit(2);
}

static void require(int success, const char *what) {
    if (!success) {
        fprintf(stderr, "LXE_GLX_ERROR %s\n", what);
        exit(1);
    }
}

static void paint(Display *dpy, Window window, const unsigned char color[3]) {
    glClearColor(color[0] / 255.f, color[1] / 255.f, color[2] / 255.f, 1.f);
    glClear(GL_COLOR_BUFFER_BIT);
    unsigned char pixel[4] = {0};
    glReadPixels(WIDTH/2, HEIGHT/2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
    printf("GLX back buffer %02x%02x%02x\n", pixel[0], pixel[1], pixel[2]);
    require(glGetError() == GL_NO_ERROR && !memcmp(pixel, color, 3), "readback");
    glXSwapBuffers(dpy, window);
    XSync(dpy, False);
    XImage *front = XGetImage(dpy, window, WIDTH/2, HEIGHT/2, 1, 1, AllPlanes, ZPixmap);
    require(front != NULL, "XGetImage front buffer");
    unsigned long rgb = XGetPixel(front, 0, 0) & 0xffffff;
    XDestroyImage(front);
    printf("GLX front buffer %06lx\n", rgb);
    require(rgb == (unsigned long)((color[0] << 16) | (color[1] << 8) | color[2]), "front buffer");
}

static unsigned long shown(Display *dpy, Window window, int x, int y) {
    XImage *image = XGetImage(dpy, window, x, y, 1, 1, AllPlanes, ZPixmap);
    require(image != NULL, "XGetImage");
    unsigned long rgb = XGetPixel(image, 0, 0) & 0xffffff;
    XDestroyImage(image);
    return rgb;
}

/* Only the named part may change. Clutter draws nothing outside of it. */
static void check_part(Display *dpy, int screen, Window window, const unsigned char color[3]) {
    require(strstr(glXQueryExtensionsString(dpy, screen), "GLX_MESA_copy_sub_buffer") != NULL,
            "GLX_MESA_copy_sub_buffer missing");
    void (*copy)(Display *, GLXDrawable, int, int, int, int) =
        (void *)glXGetProcAddressARB((const GLubyte *)"glXCopySubBufferMESA");
    unsigned long old = (color[0] << 16) | (color[1] << 8) | color[2];
    glClearColor(0, 1, 0, 1);
    glClear(GL_COLOR_BUFFER_BIT);
    copy(dpy, window, 16, 8, 32, 24);
    glXWaitGL();
    XSync(dpy, False);
    const int bottom = HEIGHT - 1 - 8, top = HEIGHT - 8 - 24;
    require(shown(dpy, window, 16, bottom) == 0x00ff00 && shown(dpy, window, 47, top) == 0x00ff00,
            "part not copied");
    require(shown(dpy, window, 15, bottom) == old && shown(dpy, window, 48, top) == old &&
            shown(dpy, window, 16, bottom + 1) == old && shown(dpy, window, 47, top - 1) == old &&
            shown(dpy, window, 16, 8) == old, "copied outside of the part");
    puts("GLX part PASS");
}

static void check_pbuffer(Display *dpy, int screen, GLXContext context, XVisualInfo *visual) {
    int attributes[] = { GLX_DRAWABLE_TYPE, GLX_PBUFFER_BIT, GLX_RENDER_TYPE, GLX_RGBA_BIT,
                         GLX_VISUAL_ID, (int)visual->visualid, None };
    int count = 0;
    GLXFBConfig *configs = glXChooseFBConfig(dpy, screen, attributes, &count);
    require(configs && count > 0, "GLX pbuffer configuration");
    int dimensions[] = { GLX_PBUFFER_WIDTH, 64, GLX_PBUFFER_HEIGHT, 48, None };
    GLXPbuffer pbuffer = glXCreatePbuffer(dpy, configs[0], dimensions);
    XFree(configs);
    require(pbuffer != None, "glXCreatePbuffer");
    require(glXMakeContextCurrent(dpy, pbuffer, pbuffer, context), "pbuffer context");
    glClearColor(0, 1, 0, 1);
    glClear(GL_COLOR_BUFFER_BIT);
    unsigned char pixel[4] = {0};
    glReadPixels(63, 47, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
    require(glGetError() == GL_NO_ERROR && !memcmp(pixel, "\0\xff\0", 3), "pbuffer readback");
    require(glXMakeContextCurrent(dpy, None, None, NULL), "release pbuffer");
    glXDestroyPbuffer(dpy, pbuffer);
    puts("GLX pbuffer 64x48 PASS");
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    int fb = argc == 2 && !strcmp(argv[1], "--indirect-fb");
    int indirect = argc == 2 && !strcmp(argv[1], "--indirect");
    int pbuffer = argc == 2 && !strcmp(argv[1], "--pbuffer");
    Display *dpy = XOpenDisplay(NULL);
    require(dpy != NULL, "XOpenDisplay");
    XSetErrorHandler(xerror);
    const int screen = DefaultScreen(dpy);
    int opcode = 0, event = 0, error = 0;
    require(XQueryExtension(dpy, "GLX", &opcode, &event, &error), "GLX extension missing");
    printf("GLX extension opcode=%d event=%d error=%d\n", opcode, event, error);
    int major, minor;
    require(glXQueryVersion(dpy, &major, &minor), "glXQueryVersion");
    printf("GLX version %d.%d\n", major, minor);
    const char *vendor = glXQueryServerString(dpy, screen, GLX_VENDOR);
    require(vendor != NULL, "GLX server vendor");
    const char *extensions = glXQueryExtensionsString(dpy, screen);
    require(extensions && *extensions, "glXQueryExtensionsString");
    printf("GLX server %s\n", vendor);
    if (major > 1 || minor >= 3) {
        int count = 0;
        GLXFBConfig *configs = glXGetFBConfigs(dpy, screen, &count);
        printf("GLX FBConfigs %d\n", count);
        if (configs) XFree(configs);
    }
    int attrs[] = { GLX_RGBA, GLX_DOUBLEBUFFER, GLX_RED_SIZE, 8, GLX_GREEN_SIZE, 8,
                    GLX_BLUE_SIZE, 8, None };
    GLXFBConfig config = NULL;
    if (fb) {
        const int request[] = { GLX_DRAWABLE_TYPE, GLX_WINDOW_BIT, GLX_RENDER_TYPE, GLX_RGBA_BIT,
                                GLX_DOUBLEBUFFER, True, GLX_DEPTH_SIZE, 24, None };
        int n, stencil, id;
        GLXFBConfig *list = glXChooseFBConfig(dpy, screen, request, &n);
        require(list && n, "glXChooseFBConfig");
        config = list[0];
        XFree(list);
        require(!glXGetFBConfigAttrib(dpy, config, GLX_FBCONFIG_ID, &id) &&
                !glXGetFBConfigAttrib(dpy, config, GLX_STENCIL_SIZE, &stencil) && !stencil,
                "first FBConfig without stencil");
        printf("GLX FBConfig %#x stencil=%d\n", id, stencil);
    }
    XVisualInfo *visual = fb ? glXGetVisualFromFBConfig(dpy, config) : glXChooseVisual(dpy, screen, attrs);
    require(visual != NULL, "glXChooseVisual RGBA double-buffer");
    printf("GLX visual %lu depth %d\n", visual->visualid, visual->depth);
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
    XStoreName(dpy, window, "LXE GLX");
    XMapWindow(dpy, window);
    XSync(dpy, False);
    GLXContext context = fb ? glXCreateNewContext(dpy, config, GLX_RGBA_TYPE, NULL, False)
                            : glXCreateContext(dpy, visual, NULL, indirect ? False : True);
    require(context != NULL, "glXCreateContext");
    if (pbuffer) check_pbuffer(dpy, screen, context, visual);
    require(glXMakeCurrent(dpy, window, context), "glXMakeCurrent");
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    require(renderer != NULL, "GL_RENDERER");
    printf("GLX direct=%d renderer=%s\n", glXIsDirect(dpy, context), renderer);
    if (fb) require(!glXIsDirect(dpy, context), "expected indirect rendering");
    const unsigned char colors[][3] = { {0xe1,0x15,0x25}, {0x11,0x3b,0xd4} };
    for (int i = 0; i < 2; ++i) {
        paint(dpy, window, colors[i]);
        if (fb) break;
        check_part(dpy, screen, window, colors[i]);
        XEvent e;
        do {
            XNextEvent(dpy, &e);
        } while (e.type != KeyPress || XLookupKeysym(&e.xkey, 0) != XK_space);
    }
    glXMakeCurrent(dpy, None, NULL);
    glXDestroyContext(dpy, context);
    XDestroyWindow(dpy, window);
    if (wa.colormap) XFreeColormap(dpy, wa.colormap);
    XFree(visual);
    XCloseDisplay(dpy);
    puts("LXE_GLX_OK");
    return 0;
}
