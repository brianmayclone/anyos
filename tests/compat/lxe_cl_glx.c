// SPDX-License-Identifier: MIT
// Exercise GL -> OpenCL -> GL through the ordinary Linux loader.
#define CL_TARGET_OPENCL_VERSION 300
#define GL_GLEXT_PROTOTYPES 1
#include <CL/cl.h>
#include <CL/cl_gl.h>
#include <GL/glx.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "kernel_il.h"

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed line %d: %s\n", __LINE__, #x); exit(1); } } while (0)
#define CL(x) do { cl_int code = (x); if (code) { fprintf(stderr, "failed line %d: %s = %d\n", __LINE__, #x, code); exit(1); } } while (0)

int main(void) {
    setvbuf(stdout, NULL, _IONBF, 0);
    Display *dpy = XOpenDisplay(NULL);
    CHECK(dpy);
    int screen = DefaultScreen(dpy);
    int attrs[] = { GLX_RGBA, GLX_DOUBLEBUFFER, GLX_RED_SIZE, 8,
                    GLX_GREEN_SIZE, 8, GLX_BLUE_SIZE, 8, None };
    XVisualInfo *v = glXChooseVisual(dpy, screen, attrs);
    CHECK(v);
    Window root = RootWindow(dpy, screen);
    XSetWindowAttributes wa = {0};
    wa.colormap = XCreateColormap(dpy, root, v->visual, AllocNone);
    Window w = XCreateWindow(dpy, root, 0, 0, 256, 128, 0, v->depth, InputOutput,
                             v->visual, CWColormap, &wa);
    CHECK(w);
    XMapWindow(dpy, w);
    GLXContext gl = glXCreateContext(dpy, v, NULL, True);
    CHECK(gl && glXMakeCurrent(dpy, w, gl));
    printf("GL renderer=%s\n", glGetString(GL_RENDERER));
    cl_platform_id platform;
    CL(clGetPlatformIDs(1, &platform, NULL));
    cl_device_id device;
    CL(clGetDeviceIDs(platform, CL_DEVICE_TYPE_GPU, 1, &device, NULL));
    cl_context_properties props[] = {
        CL_CONTEXT_PLATFORM, (intptr_t)platform, CL_GL_CONTEXT_KHR, (intptr_t)gl,
        CL_GLX_DISPLAY_KHR, (intptr_t)dpy, 0
    };
    cl_device_id match = NULL;
    CL(clGetGLContextInfoKHR(props, CL_CURRENT_DEVICE_FOR_GL_CONTEXT_KHR,
                             sizeof(match), &match, NULL));
    CHECK(device == match);
    cl_int status;
    cl_context ctx = clCreateContext(props, 1, &device, NULL, NULL, &status);
    CL(status);
    props[3] = 0;
    CHECK(!clCreateContext(props, 1, &device, NULL, NULL, &status));
    CHECK(status == CL_INVALID_GL_SHAREGROUP_REFERENCE_KHR);
    cl_command_queue q = clCreateCommandQueueWithProperties(ctx, device, NULL, &status);
    CL(status);
    cl_program p = clCreateProgramWithIL(ctx, kernel_il, sizeof(kernel_il), &status);
    CL(status);
    CL(clBuildProgram(p, 1, &device, NULL, NULL, NULL));
    cl_kernel k = clCreateKernel(p, "transform", &status);
    CL(status);
    const size_t global = 4096, local = 64;
    unsigned data[4097], ref[4097];
    GLuint name;
    glCreateBuffers(1, &name);
    glNamedBufferData(name, sizeof(data), NULL, GL_DYNAMIC_DRAW);
    CHECK(glGetError() == GL_NO_ERROR);
    cl_mem m = clCreateFromGLBuffer(ctx, CL_MEM_READ_WRITE, name, &status);
    CL(status);
    CHECK(!clCreateFromGLBuffer(ctx, CL_MEM_READ_WRITE, name, &status) && status == CL_INVALID_GL_OBJECT);
    cl_GLuint actual;
    cl_gl_object_type type;
    CL(clGetGLObjectInfo(m, &type, &actual));
    CHECK(type == CL_GL_OBJECT_BUFFER && actual == name);
    CL(clSetKernelArg(k, 0, sizeof(m), &m));
    CHECK(glXMakeCurrent(dpy, None, NULL));
    CHECK(clEnqueueAcquireGLObjects(q, 1, &m, 0, NULL, NULL) == CL_INVALID_CONTEXT);
    CHECK(glXMakeCurrent(dpy, w, gl));
    for (unsigned pass = 0; pass < 2; ++pass) {
        for (unsigned i = 0; i <= global; ++i) {
            data[i] = (pass + 5) * 0x1020304u + i * 0x87654321u;
            ref[i] = i == global ? data[i] : (data[i] * 17u + i) ^ 0x81008001u;
        }
        glNamedBufferSubData(name, 0, sizeof(data), data);
        CHECK(glGetError() == GL_NO_ERROR);
        cl_event e[3];
        CHECK(clEnqueueNDRangeKernel(q, k, 1, NULL, &global, &local, 0, NULL, NULL) == CL_INVALID_OPERATION);
        CL(clEnqueueAcquireGLObjects(q, 1, &m, 0, NULL, &e[0]));
        CHECK(clEnqueueAcquireGLObjects(q, 1, &m, 0, NULL, NULL) == CL_INVALID_OPERATION);
        CL(clEnqueueNDRangeKernel(q, k, 1, NULL, &global, &local, 1, &e[0], &e[1]));
        CL(clEnqueueReleaseGLObjects(q, 1, &m, 1, &e[1], &e[2]));
        CL(clWaitForEvents(1, &e[2]));
        for (int j = 0; j < 3; ++j) CL(clReleaseEvent(e[j]));
        CHECK(clEnqueueReadBuffer(q, m, CL_TRUE, 0, sizeof(data), data, 0, NULL, NULL) == CL_INVALID_OPERATION);
        memset(data, 0, sizeof(data));
        glGetNamedBufferSubData(name, 0, sizeof(data), data);
        CHECK(glGetError() == GL_NO_ERROR && !memcmp(data, ref, sizeof(data)));
    }
    glDeleteBuffers(1, &name);
    CHECK(clEnqueueAcquireGLObjects(q, 1, &m, 0, NULL, NULL) == CL_INVALID_GL_OBJECT);
    CL(clReleaseMemObject(m));
    CL(clReleaseKernel(k));
    CL(clReleaseProgram(p));
    CL(clReleaseCommandQueue(q));
    CL(clReleaseContext(ctx));
    glXMakeCurrent(dpy, None, NULL);
    glXDestroyContext(dpy, gl);
    XDestroyWindow(dpy, w);
    XFreeColormap(dpy, wa.colormap);
    XFree(v);
    XCloseDisplay(dpy);
    puts("LXE_GL_CL_OK passes=2 words=4096 guard=ok");
}
