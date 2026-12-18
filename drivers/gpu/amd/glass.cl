// AMD wave32 compute implementation of the compositor glass.frag.
// Bindings are the pinned scene, a tiled uniform + frost buffer, and BGRA output.
// No device library calls or hidden dispatch arguments.
static inline float sat(float x) { return x < 0.f ? 0.f : x > 1.f ? 1.f : x; }
static inline float pos(float x) { return x > 0.f ? x : 0.f; }
static inline float root(float x) { return __builtin_sqrtf(x); }
static inline float lerp(float a, float b, float t) { return a + t * (b - a); }
static inline float chan(uint color, uint shift) {
    return (float)((color >> shift) & 255) * (1.f / 255.f);
}

// Clamp to texel centres, including the last row of an odd-sized tile.
static inline float lookup(global const uint *scene, uint w, uint h,
                           float x, float y, uint shift) {
    x = x < (float)w ? pos(x) : (float)(w - 1);
    y = y < (float)h ? pos(y) : (float)(h - 1);
    uint x0 = (uint)x, y0 = (uint)y;
    uint x1 = x0 + (x0 + 1 < w), y1 = y0 + (y0 + 1 < h);
    float t = x - x0;
    float a = lerp(chan(scene[y0*w+x0],shift), chan(scene[y0*w+x1],shift), t);
    float b = lerp(chan(scene[y1*w+x0],shift), chan(scene[y1*w+x1],shift), t);
    return lerp(a,b,y-y0);
}

__attribute__((reqd_work_group_size(32, 1, 1)))
kernel void glass_bgra(global const uint *scene, global const uint *tile,
                       global uint *output, uint base, uint count) {
    uint i = __builtin_amdgcn_workgroup_id_x() * 32 + __builtin_amdgcn_workitem_id_x();
    if (i >= count) return;
    global const float *u = (global const float *)tile;
    uint w = tile[12], h = tile[13];
    // The validated plane is below 2^21 pixels. Correct rounded division.
    uint iy = (uint)((float)(base + i) * __builtin_amdgcn_rcpf((float)w));
    if (iy*w > base+i) iy--;
    if ((iy+1)*w <= base+i) iy++;
    uint ix = base + i - iy*w;
    float x = ix, y = iy, r = u[2];
    float px = x + .5f - .5f*w, py = y + .5f - .5f*h;
    float ixEdge = .5f + (ix < w-1-ix ? ix : w-1-ix);
    float iyEdge = .5f + (iy < h-1-iy ? iy : h-1-iy);
    float band = __builtin_fminf(76.f, .375f*(float)(w < h ? w : h));
    float inner = __builtin_fminf(ixEdge, iyEdge);
    float cx = pos(r - ixEdge), cy = pos(r - iyEdge);
    float depth = pos(r-root(cx*cx + cy*cy + .0001f)) + pos(inner-r);
    float curve = r + pos(band-r)*sat(inner*__builtin_amdgcn_rcpf(band));
    float sx = pos(curve - ixEdge), sy = pos(curve - iyEdge);
    float scale = __builtin_amdgcn_rcpf(root(sx*sx + sy*sy + .0001f));
    float nx = sx * (sat(px) - sat(-px)) * scale;
    float ny = sy * (sat(py) - sat(-py)) * scale;
    float s = sat(1.f-depth*__builtin_amdgcn_rcpf(band));
    float z = root(root(pos(1.f-s*s*s*s-.000001f)+.000001f));
    float a = s*s*s, b = z*z*z;
    float inv = __builtin_amdgcn_rcpf(root(a*a + b*b));
    float si = a*inv, ci = b*inv, st = si*(1.f/1.49f), ct = root(1.f-st*st);
    float shift = (si*ct - ci*st) * __builtin_amdgcn_rcpf(ci*ct + si*st);
    float bend = si*si*u[6];
    float thickness = band*(1.34f+.28f*sat((band-12.f)*(1.f/12.f))+.24f*u[7]);
    float delta = shift*thickness*u[6];
    float spread = __builtin_fminf(.108f, 3.8f*__builtin_amdgcn_rcpf(band));
    float dx = nx*delta, dy = ny*delta;
    float red = lookup(scene,w,h,x-dx*(1.f-spread),y-dy*(1.f-spread),16);
    float green = lookup(scene,w,h,x-dx,y-dy,8);
    float blue = lookup(scene,w,h,x-dx*(1.f+spread),y-dy*(1.f+spread),0);
    uint soft = tile[16+i];
    float luma = chan(soft,16)*.2126f + chan(soft,8)*.7152f + chan(soft,0)*.0722f;
    float contrast = lerp(1.f-luma,luma,u[3]);
    float tx = u[4]-x-.5f, ty = u[5]-y-.5f;
    float f = (nx*tx + ny*ty)*__builtin_amdgcn_rcpf(root(tx*tx+ty*ty+900.f));
    float specular = f*f*f*f*(.68f+.32f*f);
    float rim = sat(1.f-depth*(1.f/2.4f));
    float g = pos(1.f-ci);
    float fresnel = .04f+.96f*g*g*g*g*g;
    float shine = (.16f+.84f*specular)*(rim+fresnel*si+bend*.30f);
    float intensity = red*.2126f + green*.7152f + blue*.0722f;
    float glow = (intensity*.11f+pos(luma-intensity)*.19f)*4.f*si*(1.f-si);
    uint result = 0xff000000u;
    #pragma unroll
    for (uint j=0; j<3; j++) {
        float sharp = j==0 ? blue : j==1 ? green : red;
        float tint = lerp(j==0 ? 1.f : j==1 ? .98f : .97f,
                          j==0 ? .08f : j==1 ? .05f : .04f, u[3]);
        float c = lerp(sharp,chan(soft,j*8),u[8]*(1.f-bend));
        c = lerp(c,tint,pos(contrast-.57f)*.55f*(1.f-bend));
        c = lerp(c*(1.f-bend*.14f),1.f,sat((shine+glow)*u[6]));
        result |= (uint)(sat(c)*255.f+.5f) << (j*8);
    }
    output[i] = result;
}
