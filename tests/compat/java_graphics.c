// SPDX-License-Identifier: MIT
// Build with cc -fPIC -shared -O2 java_graphics.c -lglfw -lGL -o libgraphics.so
#include <GLFW/glfw3.h>
#include <stdio.h>

static void error(int code, const char *description) {
    fprintf(stderr, "GLFW error %d: %s\n", code, description);
}

// The JNI method accepts no arguments. Both standard leading JNI parameters
// are opaque pointers and jint is a signed 32-bit integer on Linux x86-64.
int Java_VirtualMachineTest_graphics(void *env, void *clazz) {
    (void)env;
    (void)clazz;
    glfwSetErrorCallback(error);
    if (!glfwInit()) return 1;
    printf("GLFW vulkan loader and ICD: %d\n", glfwVulkanSupported());
    glfwWindowHint(GLFW_CONTEXT_VERSION_MAJOR, 3);
    glfwWindowHint(GLFW_CONTEXT_VERSION_MINOR, 3);
    glfwWindowHint(GLFW_OPENGL_PROFILE, GLFW_OPENGL_CORE_PROFILE);
    GLFWwindow *w = glfwCreateWindow(480, 270, "LXE Java OpenGL", NULL, NULL);
    if (!w) {
        glfwTerminate();
        return 2;
    }
    glfwMakeContextCurrent(w);
    printf("Java GL version: %s\nJava GL renderer: %s\n",
           glGetString(GL_VERSION), glGetString(GL_RENDERER));
    fflush(stdout);
    int status = 0;
    for (int i = 0; i < 2; ++i) {
        glClearColor(i, 0, !i, 1);
        glClear(GL_COLOR_BUFFER_BIT);
        unsigned char pixel[4] = {0};
        glReadPixels(100, 100, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
        if (glGetError() != GL_NO_ERROR || pixel[0] != 255*i || pixel[1] ||
            pixel[2] != 255*!i) status = 3;
        glfwSwapBuffers(w);
        glfwPollEvents();
    }
    glfwDestroyWindow(w);
    glfwTerminate();
    return status;
}
