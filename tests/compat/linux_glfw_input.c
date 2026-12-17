// SPDX-License-Identifier: MIT
// Exercise game controls with the distribution's GLFW and a real X11 window.
#define GLFW_INCLUDE_NONE
#include <GLFW/glfw3.h>
#include <stdio.h>
#include <math.h>

static int press, release, left, right, lost, restored, dx, dy;
static int released_on_blur, outside, resumed;
static double last_x, last_y;

static void key(GLFWwindow *w, int code, int scan, int action, int mods) {
    (void)w; (void)scan; (void)mods;
    if (code != GLFW_KEY_W) return;
    if (action == GLFW_PRESS) { press++; puts("GLFW_W_DOWN"); }
    if (action == GLFW_RELEASE) {
        release++;
        if (lost && !restored) released_on_blur = 1;
        puts("GLFW_W_UP");
    }
}

static void button(GLFWwindow *w, int code, int action, int mods) {
    (void)w; (void)mods;
    int *state = code == GLFW_MOUSE_BUTTON_LEFT ? &left :
                 code == GLFW_MOUSE_BUTTON_RIGHT ? &right : NULL;
    if (!state) return;
    if (action == GLFW_PRESS) *state |= 1;
    if (action == GLFW_RELEASE && (*state & 1)) *state |= 2;
    printf("GLFW_BUTTON %d %d\n", code, action);
}

static void motion(GLFWwindow *w, double x, double y) {
    if (glfwGetInputMode(w, GLFW_CURSOR) != GLFW_CURSOR_DISABLED) return;
    double mx = fabs(x - last_x), my = fabs(y - last_y);
    if (mx > 3) dx++;
    if (my > 3) dy++;
    // The test moves 227 x 165 pixels from inside the 420 x 280 window
    // to the desktop beyond it. A regular hover callback misses this move.
    if (!lost && mx > 200 && my > 140) outside = 1;
    if (restored && mx > 3 && my > 3) resumed++;
    printf("GLFW_MOTION %.0f %.0f\n", x, y);
    last_x = x;
    last_y = y;
}

static void focus(GLFWwindow *w, int active) {
    (void)w;
    if (!active && press > release) { lost = 1; puts("GLFW_FOCUS_OUT"); }
    if (active && lost) { restored = 1; puts("GLFW_FOCUS_IN"); }
}

int main(void) {
    setbuf(stdout, NULL);
    if (!glfwInit()) return 1;
    glfwWindowHint(GLFW_CLIENT_API, GLFW_NO_API);
    GLFWwindow *w = glfwCreateWindow(420, 280, "GLFW controls", NULL, NULL);
    if (!w) return 2;
    glfwSetKeyCallback(w, key);
    glfwSetMouseButtonCallback(w, button);
    glfwSetCursorPosCallback(w, motion);
    glfwSetWindowFocusCallback(w, focus);
    glfwSetInputMode(w, GLFW_CURSOR, GLFW_CURSOR_DISABLED);
    glfwGetCursorPos(w, &last_x, &last_y);
    puts("GLFW_CONTROLS_READY");
    int ok = 0;
    double start = glfwGetTime();
    while (glfwGetTime() - start < 20 && !glfwWindowShouldClose(w)) {
        glfwPollEvents();
        if (press >= 3 && release == press && left == 3 && right == 3 &&
            dx >= 2 && dy >= 2 && outside && released_on_blur && resumed >= 2 &&
            glfwGetKey(w, GLFW_KEY_W) == GLFW_RELEASE) {
            ok = 1;
            break;
        }
        glfwWaitEventsTimeout(0.01);
    }
    printf("GLFW_CONTROLS key=%d/%d buttons=%d/%d motion=%d/%d focus=%d/%d "
           "edge=%d released=%d resumed=%d\n",
           press, release, left, right, dx, dy, lost, restored, outside, released_on_blur, resumed);
    glfwDestroyWindow(w);
    glfwTerminate();
    if (ok) puts("LXE_GLFW_CONTROLS_OK");
    return !ok;
}
