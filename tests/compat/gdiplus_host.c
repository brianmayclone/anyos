// SPDX-License-Identifier: MIT
// Host test of the GDI+ geometry of WXE.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "shapes.h"

static unsigned char picture[200][200];
static int put(void *context, int y, int x, int count, const u8 *coverage) {
    (void)context;
    if (y < 0 || x < 0 || y >= 200 || x + count > 200) abort();
    memcpy(picture[y] + x, coverage, (size_t)count);
    return GP_OK;
}
static double area(const Path *p, int smooth) {
    memset(picture, 0, sizeof picture);
    Path flat;
    if (gp_path_flatten(p, NULL, .1f, &flat) || gp_raster(&flat, (Span){0, 0, 200, 200}, smooth, put, NULL)) abort();
    gp_path_free(&flat);
    double sum = 0;
    for (int i = 0; i < 40000; ++i) sum += ((unsigned char *)picture)[i] / 255.;
    return sum;
}
static int failed;
static void near(const char *what, double got, double want, double error) {
    if (fabs(got - want) <= error) return;
    printf("%s: %g, expected %g\n", what, got, want);
    failed = 1;
}
static double stroke(const Path *p, Stroke pen) {
    Path flat, out;
    if (gp_path_flatten(p, NULL, .05f, &flat) || gp_stroke(&flat, &pen, &out)) abort();
    double sum = area(&out, 1);
    gp_path_free(&flat);
    gp_path_free(&out);
    return sum;
}
int main(void) {
    const double pi = 3.14159265358979;
    Path p;
    gp_path_init(&p, FILL_ALTERNATE);
    gp_path_rect(&p, (RectF){10.25f, 20.5f, 30, 40});
    near("smooth box", area(&p, 1), 1200, 1);
    near("sharp box", area(&p, 0), 1200, 0);
    gp_path_rect(&p, (RectF){-50, -50, 1000, 1000});
    near("box with a hole beyond the edges", area(&p, 1), 40000 - 1200, 2);
    p.fill = FILL_WINDING;
    near("the same with winding", area(&p, 1), 40000, .1);
    gp_path_free(&p);
    gp_path_arc(&p, (RectF){20, 20, 100, 60}, 0, 360, 1);
    near("points of an ellipse", p.count, 13, 0);
    near("ellipse", area(&p, 1), pi * 50 * 30, 5);
    near("ring", stroke(&p, (Stroke){.width = 4, .miter = 10}), 4 * 255.4, 8);
    gp_path_free(&p);
    gp_path_arc(&p, (RectF){20, 20, 100, 60}, 0, 90, 0);
    near("quarter ends below", p.points[p.count - 1].y, 80, .01);
    near("quarter ends in the middle", p.points[p.count - 1].x, 70, .01);
    gp_path_segment(&p, (PointF[]){{70, 80}, {70, 50}}, 2, PT_LINE);
    near("joined without a point twice", p.count, 5, 0);
    near("quarter", area(&p, 1), pi * 50 * 30 / 4, 3);
    gp_path_free(&p);
    gp_path_segment(&p, (PointF[]){{50, 50}, {150, 50}}, 2, PT_LINE);
    near("line", stroke(&p, (Stroke){.width = 10}), 1000, 1);
    near("line with square ends", stroke(&p, (Stroke){.width = 10, .start = CAP_SQUARE, .end = CAP_SQUARE}), 1100, 1);
    near("line with round ends", stroke(&p, (Stroke){.width = 10, .start = CAP_ROUND, .end = CAP_ROUND}), 1000 + 25 * pi, 2);
    float dashes[2] = {1, 1};
    near("dashes", stroke(&p, (Stroke){.width = 10, .dashes = dashes, .dash_count = 2}), 500, 2);
    near("dashes with offset", stroke(&p, (Stroke){.width = 10, .dashes = dashes, .dash_count = 2, .dash_offset = 1.5f}), 500, 2);
    gp_path_segment(&p, (PointF[]){{150, 50}, {150, 100}}, 2, PT_LINE);
    near("corner, miter", stroke(&p, (Stroke){.width = 10, .miter = 10}), 1000 + 500, 2);
    near("corner, bevel", stroke(&p, (Stroke){.width = 10, .join = JOIN_BEVEL}), 1500 - 12.5, 2);
    p.types[p.count - 1] |= PT_CLOSE;
    Path flat;
    gp_path_flatten(&p, NULL, .25f, &flat);
    near("inside", gp_path_contains(&flat, (PointF){140, 60}), 1, 0);
    near("outside", gp_path_contains(&flat, (PointF){60, 90}), 0, 0);
    gp_path_free(&flat);
    gp_path_free(&p);
    // Regions
    static u8 mask[40000];
    Region r, with;
    gp_region_init(&r, REGION_INFINITE);
    gp_region_init(&with, REGION_RECT);
    with.rect = (RectF){10, 10, 100, 100};
    gp_region_combine(&r, &with, COMBINE_INTERSECT);
    gp_path_arc(&p, (RectF){10, 10, 100, 100}, 0, 360, 1);
    gp_region_set_path(&with, &p);
    gp_region_combine(&r, &with, COMBINE_EXCLUDE);
    Matrix m = {{0, 1.5f, -1.5f, 0, 190, 0}}; // rotated and larger
    Region copy;
    if (gp_region_copy(&r, &copy) || gp_region_transform(&copy, &m) || gp_region_mask(&copy, NULL, (Span){0, 0, 200, 200}, mask)) abort();
    double sum = 0;
    for (int i = 0; i < 40000; ++i) sum += mask[i];
    near("corners around a circle", sum, 2.25 * (10000 - pi * 2500), 40);
    near("bounds", gp_region_bounds(&copy).w, 150, .01);
    gp_region_free(&r);
    gp_region_free(&copy);
    gp_path_free(&p);
    Matrix back = m;
    gp_invert(&back);
    back = gp_multiply(&m, &back);
    for (int i = 0; i < 6; ++i) near("inverse", back.m[i], i == 0 || i == 3, 1e-4);
    // Random curves far beyond the edges
    srand(1);
    for (int k = 0; k < 100; ++k) {
        for (int i = 0; i < 30; ++i) {
            PointF c[4];
            for (int j = 0; j < 4; ++j) c[j] = (PointF){(float)(rand() % 2000 - 900), (float)(rand() % 2000 - 900)};
            gp_path_segment(&p, c, 4, PT_BEZIER);
            if (rand() % 5 == 0) p.fresh = 1;
        }
        area(&p, k & 1);
        stroke(&p, (Stroke){.width = (float)(rand() % 50) / 7, .join = k % 4, .start = k % 25, .end = k % 5, .miter = 4, .dashes = dashes, .dash_count = k % 3 ? 0 : 2});
        gp_path_free(&p);
    }
    if (!failed) puts("GDI+ geometry ok");
    return failed;
}
