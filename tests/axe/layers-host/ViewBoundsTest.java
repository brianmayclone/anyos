/*
 * Run from the repository root with a JDK.
 * out=$(mktemp -d)
 * javac -d "$out" bin/axe/runtime/java/org/anyos/axe/ViewBounds.java tests/axe/layers-host/ViewBoundsTest.java
 * java -cp "$out" org.anyos.axe.ViewBoundsTest
 */
package org.anyos.axe;

/** Canvas save counts passed by Layers. Zero dimensions select the window. */
public final class ViewBoundsTest {
    private static void expect(ViewBounds b, int width, int height) {
        if (b.width != width || b.height != height) {
            throw new AssertionError("expected " + width + "x" + height
                    + ", got " + b.width + "x" + b.height);
        }
    }

    public static void main(String[] args) {
        ViewBounds b = new ViewBounds();
        expect(b, 0, 0);
        b.enter(2, 420, 629);
        b.enter(5, 420, 503); // Two intermediate saves did not change views.
        b.enter(6, 60, 79);
        expect(b, 60, 79);
        b.restore(5); // One restore retains the view at this save count.
        expect(b, 420, 503);
        b.restore(4);
        expect(b, 420, 629);
        b.enter(5, 390, 400);
        b.enter(7, 100, 200);
        b.restore(2); // restoreToCount across both views.
        expect(b, 420, 629);
        b.restore(1);
        expect(b, 0, 0);

        // Reuse the stack after a resize and exercise multiple expansions.
        for (int d = 2; d <= 80; d++) b.enter(d, 800 - d, 600 - d);
        for (int d = 80; d >= 2; d--) {
            expect(b, 800 - d, 600 - d);
            b.restore(d - 1);
        }
        expect(b, 0, 0);
        b.enter(2, 317, 400);
        b.enter(3, 0, 300);
        b.enter(3, 300, 0);
        expect(b, 317, 400);
        b.restore(1);
        expect(b, 0, 0);
        System.out.println("PASS software canvas view bounds");
    }
}
