// SPDX-License-Identifier: MIT
// Build-only GLSL vocabulary for the compositor fragment pass. The generated
// shader executes from the anyOS channel's code page, without a CUDA runtime.
#include <math.h>
#define GPU __device__ __forceinline__
struct vec2 {
    float x,y;
    GPU vec2(float a, float b): x(a),y(b) {}
    GPU vec2(float a): x(a),y(a) {}
};
struct vec3 {
    float x,y,z;
    GPU vec3(float a, float b, float c): x(a),y(b),z(c) {}
    GPU vec3(float a): x(a),y(a),z(a) {}
};
struct vec4 { float x,y,z,w; };
#define OP(op) \
    GPU vec2 operator op(vec2 a,vec2 b){return {a.x op b.x,a.y op b.y};} \
    GPU vec3 operator op(vec3 a,vec3 b){return {a.x op b.x,a.y op b.y,a.z op b.z};}
OP(+)
OP(-)
OP(*)
OP(/)
GPU vec2 abs(vec2 v){return {fabsf(v.x),fabsf(v.y)};}
GPU vec2 max(vec2 a,vec2 b){return {fmaxf(a.x,b.x),fmaxf(a.y,b.y)};}
GPU float clamp(float x,float l,float h){return fminf(h,fmaxf(l,x));}
GPU vec2 clamp(vec2 v,float l,float h){return {clamp(v.x,l,h),clamp(v.y,l,h)};}
GPU float dot(vec3 a,vec3 b){return a.x*b.x+a.y*b.y+a.z*b.z;}
GPU float mix(float a,float b,float t){return a+t*(b-a);}
GPU vec3 mix(vec3 a,vec3 b,float t){return a+t*(b-a);}
using Pixel = unsigned;
GPU float component(Pixel value, unsigned shift){return ((value >> shift)&255)*(1.f/255.f);}
GPU unsigned pack(float v){return __float2uint_rn(clamp(v,0.f,1.f)*255.f);}

// Linear, clamp-to-edge sampling on the SM. The inputs are top-down,
// tightly packed ARGB, and the diffuse sample is always at the texel centre.
template<unsigned shift>
GPU float sample(const Pixel *src, unsigned w, unsigned h, vec2 uv){
    float x = clamp(uv.x*w-0.5f,0.f,w-1);
    float y = clamp(uv.y*h-0.5f,0.f,h-1);
    unsigned l = unsigned(x), t = unsigned(y);
    unsigned r = min(l+1,w-1), b = min(t+1,h-1);
    float a = mix(component(src[t*w+l],shift),component(src[t*w+r],shift),x-l);
    float c = mix(component(src[b*w+l],shift),component(src[b*w+r],shift),x-l);
    return mix(a,c,y-t);
}

extern "C" __global__ __launch_bounds__(128)
void glass(const Pixel *scene, const Pixel *frost, Pixel *out, unsigned w, unsigned h,
           vec4 surface, vec4 light, vec4 material) {
    unsigned i = blockIdx.x * 128 + threadIdx.x;
    if (i >= w*h) return;
    vec2 uv((float(i%w)+0.5f)/w,(float(i/w)+0.5f)/h);
    #include "glass.inc"
}
