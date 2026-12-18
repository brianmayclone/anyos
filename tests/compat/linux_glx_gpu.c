// SPDX-License-Identifier: MIT
// Build on Linux: cc -O2 linux_glx_gpu.c -lGL -lX11 -o glxgpu
// Install as /opt/glxgpu in the LXE rootfs with libgl1 and libglx-mesa0.
#define _POSIX_C_SOURCE 200809L
#define GL_GLEXT_PROTOTYPES 1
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

static void transformed(Display *dpy, Window window) {
    glClearColor(0, 0, 0, 1);
    glClear(GL_COLOR_BUFFER_BIT);
    glMatrixMode(GL_PROJECTION);
    glPushMatrix();
    glLoadIdentity();
    glOrtho(-2, 2, -1, 1, -1, 1);
    GLdouble projection[16] = {0};
    glGetDoublev(GL_PROJECTION_MATRIX, projection);
    require(projection[0] == 0.5 && projection[5] == 1, "orthographic projection");

    glMatrixMode(GL_MODELVIEW);
    glPushMatrix();
    glTranslatef(1, 0, 0);
    glRotatef(90, 0, 0, 2);
    glScalef(0.75f, 1, 1);
    GLfloat model[16] = {0};
    glGetFloatv(GL_MODELVIEW_MATRIX, model);
    require(model[1] == 0.75f && model[4] == -1 && model[12] == 1, "modelview order");
    // The projected vertices should land at (392,32), (392,224), (280,128).
    glBegin(GL_TRIANGLES);
    glColor3f(1, 0, 0); glVertex3f(-1, -0.5f, 0);
    glColor3f(0, 1, 0); glVertex3f( 1, -0.5f, 0);
    glColor3f(0, 0, 1); glVertex3f( 0,  0.5f, 0);
    glEnd();
    glPopMatrix();

    glPushMatrix();
    glTranslated(-1, 0, 0);
    glBegin(GL_QUADS);
    glColor3f(1, 0.5f, 0.25f);
    glVertex2f(-0.5f, -0.5f); glVertex2f(0.5f, -0.5f);
    glVertex2f( 0.5f,  0.5f); glVertex2f(-0.5f, 0.5f);
    glEnd();
    glPopMatrix();
    glMatrixMode(GL_PROJECTION);
    glPopMatrix();
    glMatrixMode(GL_MODELVIEW);
    GLint depth = 0;
    glGetIntegerv(GL_MODELVIEW_STACK_DEPTH, &depth);
    require(depth == 1 && glGetError() == GL_NO_ERROR, "stack restoration");
    pixel(364, 80, 159, 33, 63);
    pixel(364, 176, 32, 161, 63);
    pixel(308, 128, 32, 33, 190);
    pixel(84, 96, 255, 128, 64);
    pixel(140, 160, 255, 128, 64);
    pixel(224, 128, 0, 0, 0);
    glXSwapBuffers(dpy, window);
    XSync(dpy, False);
    puts("GLXGPU transformed triangle and quad PASS");
}

static void check_compute(Display *dpy, Window window, GLXContext old,
                          PFNGLXCREATECONTEXTATTRIBSARBPROC create, GLXFBConfig config, int gl45) {
    int attrs[] = { GLX_CONTEXT_MAJOR_VERSION_ARB, 4, GLX_CONTEXT_MINOR_VERSION_ARB, gl45 ? 5 : 2,
                    GLX_CONTEXT_PROFILE_MASK_ARB, GLX_CONTEXT_CORE_PROFILE_BIT_ARB, None };
    GLXContext core = create(dpy, config, NULL, True, attrs);
    require(core && glXMakeCurrent(dpy, window, core) && glXIsDirect(dpy, core), "GLX core context");
    printf("GLXGPU core profile %s\n", glGetString(GL_VERSION));
    GLint blocks;
    glGetIntegerv(GL_MAX_VERTEX_UNIFORM_BLOCKS, &blocks);
    printf("GLXGPU vertex uniform blocks=%d\n", blocks);
    // GL 4.1 requires 16384 pixels per axis. Exercise the last pixel
    // without exhausting the LXE per-resource allocation budget.
    GLuint fbo, texture;
    glGenFramebuffers(1, &fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glGenTextures(1, &texture);
    glBindTexture(GL_TEXTURE_2D, texture);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, 16384, 1, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, texture, 0);
    require(glCheckFramebufferStatus(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE, "16K FBO");
    glClearColor(0.25f, 0.5f, 0.75f, 1.f);
    glClear(GL_COLOR_BUFFER_BIT);
    pixel(16383, 0, 64, 128, 191);
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    glDeleteFramebuffers(1, &fbo);
    glDeleteTextures(1, &texture);
    const char *src = "#version 420\n"
        "#extension GL_ARB_compute_shader : require\n"
        "#extension GL_ARB_shader_storage_buffer_object : require\n"
        "layout(local_size_x=8) in;"
        "layout(std430,binding=0) buffer Result { uint data[]; };"
        "void main(){uint i=gl_GlobalInvocationID.x; data[i]=i*i+17u;}";
    GLuint shader = glCreateShader(GL_COMPUTE_SHADER);
    glShaderSource(shader, 1, &src, NULL);
    glCompileShader(shader);
    GLint ok = 0;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &ok);
    require(ok, "compute shader compilation");
    GLuint program = glCreateProgram();
    glAttachShader(program, shader);
    glLinkProgram(program);
    glGetProgramiv(program, GL_LINK_STATUS, &ok);
    require(ok, "compute shader link");
    glUseProgram(program);
    GLuint buffer, data[32] = {0};
    glGenBuffers(1, &buffer);
    glBindBuffer(GL_SHADER_STORAGE_BUFFER, buffer);
    glBufferData(GL_SHADER_STORAGE_BUFFER, sizeof(data), NULL, GL_DYNAMIC_READ);
    glBindBufferBase(GL_SHADER_STORAGE_BUFFER, 0, buffer);
    glDispatchCompute(4, 1, 1);
    glMemoryBarrier(GL_BUFFER_UPDATE_BARRIER_BIT);
    glGetBufferSubData(GL_SHADER_STORAGE_BUFFER, 0, sizeof(data), data);
    require(glGetError() == GL_NO_ERROR, "compute dispatch and readback");
    for (unsigned i = 0; i < 32; ++i)
        require(data[i] == i * i + 17, "unexpected shader storage buffer value");
    glDeleteBuffers(1, &buffer);
    int tested = 0;
    GLint extensions;
    glGetIntegerv(GL_NUM_EXTENSIONS, &extensions);
    for (GLint i = 0; i < extensions; ++i) {
        const char *name = (const char *)glGetStringi(GL_EXTENSIONS, i);
        if (!name || strcmp(name, "GL_ARB_buffer_storage")) continue;
        // Submit twice without unmapping. The CPU changes an input each
        // time and observes GPU writes through the same mapped address.
        const char *update = "#version 430\n"
            "layout(local_size_x=8) in;"
            "layout(std430,binding=0) buffer Result { uint data[]; };"
            "void main(){uint i=gl_GlobalInvocationID.x; data[i]=data[i]*5u+3u;}";
        glShaderSource(shader, 1, &update, NULL);
        glCompileShader(shader);
        glLinkProgram(program);
        glGetProgramiv(program, GL_LINK_STATUS, &ok);
        require(ok, "persistent compute shader link");
        glUseProgram(program);
        if (gl45) glCreateBuffers(1, &buffer);
        else glGenBuffers(1, &buffer);
        glBindBuffer(GL_SHADER_STORAGE_BUFFER, buffer);
        GLbitfield flags = GL_MAP_READ_BIT | GL_MAP_WRITE_BIT |
            GL_MAP_COHERENT_BIT | GL_MAP_PERSISTENT_BIT;
        if (gl45) glNamedBufferStorage(buffer, 3 * 1024 * 1024, NULL, flags);
        else glBufferStorage(GL_SHADER_STORAGE_BUFFER, sizeof(data), NULL, flags);
        // The last page exercises a second DMA stripe beyond the 2 MiB staging area.
        GLintptr offset = gl45 ? 3 * 1024 * 1024 - 4096 : 0;
        volatile GLuint *mapped = glMapBufferRange(GL_SHADER_STORAGE_BUFFER, offset, sizeof(data), flags);
        require(mapped && glGetError() == GL_NO_ERROR, "persistent coherent map");
        glBindBufferRange(GL_SHADER_STORAGE_BUFFER, 0, buffer, offset, sizeof(data));
        for (unsigned pass = 1; pass <= 2; ++pass) {
            for (unsigned j = 0; j < 32; ++j) mapped[j] = pass * 100 + j;
            glDispatchCompute(4, 1, 1);
            glFinish();
            require(glGetError() == GL_NO_ERROR, "persistent dispatch");
            for (unsigned j = 0; j < 32; ++j)
                require(mapped[j] == (pass * 100 + j) * 5 + 3, "coherent mapped output");
        }
        require(glUnmapBuffer(GL_SHADER_STORAGE_BUFFER), "persistent unmap");
        glDeleteBuffers(1, &buffer);
        tested = 1;
        puts("GLXGPU persistent coherent PASS");
        break;
    }
    require(!gl45 || tested, "missing ARB_buffer_storage");
    glDeleteProgram(program);
    glDeleteShader(shader);
    require(glXMakeCurrent(dpy, window, old), "restore GLX after compute");
    glXDestroyContext(dpy, core);
    puts("GLXGPU compute PASS");
}

static void check_profiles(Display *dpy, Window window, GLXContext old, int compute) {
    PFNGLXCREATECONTEXTATTRIBSARBPROC create = (PFNGLXCREATECONTEXTATTRIBSARBPROC)
        glXGetProcAddress((const GLubyte *)"glXCreateContextAttribsARB");
    require(create != NULL, "GLX_ARB_create_context");
    int n = 0;
    int config_args[] = { GLX_DOUBLEBUFFER, True, GLX_DRAWABLE_TYPE, GLX_WINDOW_BIT,
                          GLX_RENDER_TYPE, GLX_RGBA_BIT, None };
    GLXFBConfig *configs = glXChooseFBConfig(dpy, DefaultScreen(dpy), config_args, &n);
    require(configs && n > 0, "GLX ES FBConfig");
    if (compute) check_compute(dpy, window, old, create, configs[0], compute == 2);
    int attribs[] = { GLX_CONTEXT_MAJOR_VERSION_ARB, 2, GLX_CONTEXT_MINOR_VERSION_ARB, 0,
                      GLX_CONTEXT_PROFILE_MASK_ARB, GLX_CONTEXT_ES_PROFILE_BIT_EXT, None };
    GLXContext es = create(dpy, configs[0], NULL, True, attribs);
    XFree(configs);
    require(es && glXMakeCurrent(dpy, window, es) && glXIsDirect(dpy, es), "GLX ES profile");
    const char *version = (const char *)glGetString(GL_VERSION);
    require(version && !strncmp(version, "OpenGL ES ", 10), "actual ES driver");
    printf("GLXGPU ES profile %s\n", version);
    glClearColor(0.25f, 0.5f, 0.75f, 1.f);
    glClear(GL_COLOR_BUFFER_BIT);
    pixel(17, 18, 64, 128, 191);
    require(glXMakeCurrent(dpy, window, old), "restore GLX context");
    glXDestroyContext(dpy, es);
    puts("GLXGPU ES profile PASS");
}

int main(int argc, char **argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    int cpu = argc == 2 && !strcmp(argv[1], "--cpu");
    int compute = argc == 2 && !strcmp(argv[1], "--compute");
    if (argc == 2 && !strcmp(argv[1], "--gl45")) compute = 2;
    require(argc == 1 || cpu || compute, "expected --gl45, --compute, --cpu or no arguments");
    const char *indirect = getenv("LIBGL_ALWAYS_INDIRECT");
    const char *driver = getenv("GALLIUM_DRIVER");
    int direct = driver && !strcmp(driver, "virpipe");
    require(!compute || direct, "compute test requires --virgl");
    require((direct && !cpu) || (indirect && !strcmp(indirect, "1")),
            "launch via lxe gui --indirect or --virgl");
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
    require(!!glXIsDirect(dpy, context) == direct, "unexpected GLX context type");
    const char *renderer = (const char *)glGetString(GL_RENDERER);
    const char *vendor = (const char *)glGetString(GL_VENDOR);
    require(renderer && vendor, "glGetString");
    printf("GLXGPU %s vendor=%s renderer=%s\n", direct ? "direct" : "indirect", vendor, renderer);
    if (direct) {
        printf("GLXGPU GL version=%s\n", glGetString(GL_VERSION));
        require(strstr(renderer, "virgl") && !strstr(renderer, "llvmpipe"), "Mesa VirGL renderer");
    } else {
        const char *expected = cpu ? "anyOS libgl software indirect GLX" : "anyOS virgl indirect GLX";
        require(!strcmp(vendor, "anyOS") && !strcmp(renderer, expected), "renderer");
    }
    for (int i = 0; i < 2; ++i) {
        frame(dpy, window, i);
        XEvent e;
        do {
            XNextEvent(dpy, &e);
        } while (e.type != KeyPress || XLookupKeysym(&e.xkey, 0) != XK_space);
    }
    transformed(dpy, window);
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
    if (direct) check_profiles(dpy, window, context, compute);
    require(glXMakeCurrent(dpy, None, NULL), "release context");
    glXDestroyContext(dpy, context);
    if (cpu) {
        // Releasing and recreating a context on the same display must also
        // release the process-local rasterizer and restore its default MVP.
        context = glXCreateContext(dpy, visual, NULL, False);
        require(context != NULL && glXMakeCurrent(dpy, window, context), "recreate context");
        glViewport(112, 0, 224, 128);
        draw(1);
        pixel(224, 48, 85, 85, 85);
        pixel(224, 192, 153, 54, 24);
        require(glXMakeCurrent(dpy, None, NULL), "release recreated context");
        glXDestroyContext(dpy, context);
        puts("GLXGPU software context recreation PASS");
    }
    XDestroyWindow(dpy, window);
    if (wa.colormap) XFreeColormap(dpy, wa.colormap);
    XFree(visual);
    XCloseDisplay(dpy);
    puts("GLXGPU_OK");
    return 0;
}
