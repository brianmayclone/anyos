// SPDX-License-Identifier: MIT
// Geometry objects: arcs, basic shapes, groups, transforms and queries.
typedef struct { void **v; float edges[64]; unsigned n, begun, closed, mode; } D2Outline;
static void d2_outline_mode(D2Outline *o, unsigned mode) { o->mode = mode; }
static void d2_outline_flags(D2Outline *o, unsigned flags) { (void)o; (void)flags; }
static void d2_outline_begin(D2Outline *o, uint64_t at, unsigned hollow) {
    __builtin_memcpy(o->edges + o->n, &at, 8);
    o->n += 2;
    o->begun += 1 + 16 * hollow;
}
static void d2_outline_lines(D2Outline *o, const float *p, unsigned count) {
    for (unsigned i = 0; i < 2 * count && o->n < 64; ++i) o->edges[o->n++] = p[i];
}
static void d2_outline_end(D2Outline *o, unsigned closed) { o->closed += closed; }
static int d2_near(float a, float b) { return a - b < .02f && b - a < .02f; }
static uint64_t d2_point(float x, float y) {
    float p[2] = {x, y};
    uint64_t bits;
    __builtin_memcpy(&bits, p, 8);
    return bits;
}
static int d2_box(D2Object *o, const float *matrix, float l, float t, float r, float b) {
    float box[4];
    return !D2_FN(o,4,unsigned,const float *,float *)(o,matrix,box) &&
           d2_near(box[0],l) && d2_near(box[1],t) && d2_near(box[2],r) && d2_near(box[3],b);
}
static int d2_hit(D2Object *o, float x, float y) {
    int hit = -1;
    return D2_FN(o,7,unsigned,uint64_t,const float *,float,int *)(o,d2_point(x,y),NULL,.25f,&hit) ? -1 : hit;
}
static __declspec(noinline) int test_geometries(D2Object *f) {
    static const unsigned group_id[] = {0x2cd906a6,0x11dc12e2,0x1100ed9f,0xf955a043};
    static const unsigned path_id[] = {0x2cd906a5,0x11dc12e2,0x1100ed9f,0xf955a043};
    static const float rect[] = {1,2,11,8}, round[] = {0,0,20,10,4,3}, oval[] = {10,10,6,4};
    static const float move[] = {2,0,0,1,5,0};
    D2Object *box, *corner, *ellipse, *group, *moved, *path, *sink, *copy;
    float data[6], length;
    if (D2_FN(f,5,unsigned,const float *,D2Object **)(f,rect,&box) || !d2_box(box,NULL,1,2,11,8) ||
        D2_FN(f,6,unsigned,const float *,D2Object **)(f,round,&corner) || !d2_box(corner,NULL,0,0,20,10) ||
        D2_FN(f,7,unsigned,const float *,D2Object **)(f,oval,&ellipse) || !d2_box(ellipse,NULL,4,6,16,14)) return 1;
    D2_FN(box,17,void,float *)(box,data);
    if (data[0] != 1 || data[3] != 8 || d2_hit(box,5,5) != 1 || d2_hit(box,12,5) || d2_hit(corner,.3f,.3f) ||
        d2_hit(corner,10,5) != 1 || d2_hit(ellipse,10,13.8f) != 1 || d2_hit(ellipse,15,13)) return 2;
    if (D2_FN(box,14,unsigned,const float *,float,float *)(box,NULL,.25f,&length) || !d2_near(length,32)) return 3;
    // Alternate fill leaves the overlap of both rectangles empty.
    static const float inner[] = {4,4,6,6};
    D2Object *hole, *parts[2], *back[2];
    parts[0] = box;
    parts[1] = NULL;
    if (D2_FN(f,5,unsigned,const float *,D2Object **)(f,inner,&hole)) return 4;
    group = (void *)1;
    if (D2_FN(f,8,unsigned,unsigned,D2Object **,unsigned,D2Object **)(f,0,parts,2,&group) != 0x80070057 || group) return 5;
    parts[1] = hole;
    if (D2_FN(f,8,unsigned,unsigned,D2Object **,unsigned,D2Object **)(f,0,parts,2,&group) ||
        d2_hit(group,2,3) != 1 || d2_hit(group,5,5) || D2_FN(group,18,unsigned)(group) != 2 ||
        D2_QUERY(group,path_id,&copy) != 0x80004002 || D2_QUERY(group,group_id,&copy) || copy != group ||
        D2_DROP(copy) != 1) return 6;
    D2_FN(group,19,void,D2Object **,unsigned)(group,back,2);
    if (back[0] != box || back[1] != hole || D2_DROP(back[0]) != 2 || D2_DROP(back[1]) != 2 || D2_DROP(hole) != 1) return 7;
    if (D2_FN(f,9,unsigned,D2Object *,const float *,D2Object **)(f,group,move,&moved) ||
        !d2_box(moved,NULL,7,2,27,8) || !d2_box(moved,move,19,2,59,8) || d2_hit(moved,15,5)) return 8;
    D2_FN(moved,18,void,float *)(moved,data);
    if (data[0] != 2 || data[4] != 5) return 9;
    static void *slots[] = {NULL,NULL,NULL,d2_outline_mode,d2_outline_flags,d2_outline_begin,d2_outline_lines,NULL,d2_outline_end};
    static D2Outline outline;
    outline.v = slots;
    outline.mode = 9;
    if (D2_FN(moved,9,unsigned,unsigned,const float *,float,D2Outline *)(moved,1,NULL,.25f,&outline) ||
        outline.mode || outline.begun != 2 || outline.closed != 2 || outline.n != 16 ||
        outline.edges[0] != 7 || outline.edges[1] != 2 || outline.edges[8] != 13) return 10;
    // A clockwise half circle from (0,0) to (10,0) rises above the chord.
    typedef struct { float p[5]; unsigned clockwise, large; } Segment;
    static const Segment arc = {{10,0,5,5,0},1,0};
    // Radii that are too small scale up to a half circle.
    static const Segment tail = {{20,0,1,1,0},0,0};
    if (D2_FN(f,10,unsigned,D2Object **)(f,&path) || D2_FN(path,17,unsigned,D2Object **)(path,&sink)) return 11;
    D2_FN(sink,5,void,uint64_t,unsigned)(sink,d2_point(0,0),0);
    D2_FN(sink,14,void,const void *)(sink,&arc);
    D2_FN(sink,14,void,const void *)(sink,&tail);
    D2_FN(sink,8,void,unsigned)(sink,1);
    if (D2_FN(sink,9,unsigned)(sink) || D2_DROP(sink) || !d2_box(path,NULL,0,-5,20,5) ||
        d2_hit(path,5,-3) != 1 || d2_hit(path,15,3) != 1 || d2_hit(path,5,3) || d2_hit(path,15,-3)) return 12;
    if (D2_FN(path,14,unsigned,const float *,float,float *)(path,NULL,.25f,&length) || length < 50.8f || length > 51.5f) return 13;
    if (D2_DROP(path) || D2_DROP(moved) || D2_DROP(group) || D2_DROP(box) || D2_DROP(corner) || D2_DROP(ellipse)) return 14;
    return 0;
}
