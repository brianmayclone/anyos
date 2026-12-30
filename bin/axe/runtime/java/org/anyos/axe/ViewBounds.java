package org.anyos.axe;

/** View sizes on the software canvas save stack. Reuse storage between draws. */
final class ViewBounds {
    private int[] stack = new int[48];
    private int used;
    int width, height;

    void enter(int depth, int w, int h) {
        if (depth <= 1 || w <= 0 || h <= 0) return;
        restore(depth - 1);
        if (used == stack.length) stack = java.util.Arrays.copyOf(stack, used * 2);
        stack[used++] = depth;
        stack[used++] = width;
        stack[used++] = height;
        width = w;
        height = h;
    }

    void restore(int depth) {
        while (used > 0 && stack[used - 3] > depth) {
            height = stack[--used];
            width = stack[--used];
            --used;
        }
    }
}
