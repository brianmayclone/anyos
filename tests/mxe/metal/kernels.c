// Kernels for the translator of Metal functions. The test runs each one as
// ordinary code and through Vulkan and compares every byte.
// Arguments: input, output, the number of the thread.
#ifdef NATIVE
#define DEVICE
#define CONSTANT static const
#else
#define DEVICE __attribute__((address_space(1)))
#define CONSTANT static const __attribute__((address_space(2)))
#endif
typedef unsigned uint; typedef unsigned char uchar; typedef unsigned short ushort; typedef unsigned long ulong;
typedef float float4 __attribute__((ext_vector_type(4))); typedef uint uint4 __attribute__((ext_vector_type(4))); typedef uchar uchar4 __attribute__((ext_vector_type(4)));
#define KERNEL(name) void name(const DEVICE uint *in, DEVICE uint *out, uint id)

KERNEL(numbers) { uint a = in[id], b = in[id + 1] | 1; int s = (int)a, t = (int)b; out[id] = (a / b) ^ (a % b) + (uint)(s / (t | 1)) - (uint)(s % (t | 1)) + (a >> (b & 31)) + (uint)(s >> (b & 31)) + (a << (b & 31)); }
KERNEL(small) { const DEVICE uchar *b = (const DEVICE uchar *)in; const DEVICE ushort *h = (const DEVICE ushort *)in; DEVICE uchar *o = (DEVICE uchar *)out; uchar x = b[id * 3 + 1]; signed char y = (signed char)b[id]; ushort z = h[id]; o[id * 4] = x + 7; o[id * 4 + 1] = (uchar)(y >> 2); o[id * 4 + 2] = (uchar)(z * 3 >> 4); o[id * 4 + 3] = (uchar)(x > z); }
KERNEL(large) { ulong a = (ulong)in[id] << 32 | in[id + 1]; long s = (long)a; a = a * 6364136223846793005ul + (ulong)(s >> 7) + (a ^ a >> 33); out[id] = (uint)(a >> 32) ^ (uint)a; }
KERNEL(unaligned) { typedef struct __attribute__((packed)) { uchar a; uint b; ushort c; } odd; const DEVICE odd *p = (const DEVICE odd *)in + id; out[id] = p->b * 3 + p->a + p->c; }
KERNEL(loops) { uint sum = 0; for (uint i = 0; i < in[id] % 37; i++) { if ((in[i] ^ id) % 5 == 0) continue; if (sum > 4000000000u) break; for (uint k = i; k; k /= 3) { sum += in[k] & 255; if (sum % 11 == 3) break; } sum ^= i; } out[id] = sum; }
KERNEL(early) { uint v = in[id]; if (v % 7 == 0) { out[id] = 1; return; } while (v > 9) { if (v % 13 == 5) { out[id] = v; return; } v = v / 2 + v % 3; } if (v == 4) return; out[id] = v ^ 0x55; }
KERNEL(choices) { uint r; switch (in[id] % 9) { case 0: r = 5; break; case 1: r = in[id] >> 3; case 2: r = id * 3; break; case 5: r = 77; if (id & 1) break; r++; case 6: r = 12 + id; break; case 8: out[id] = 99; return; default: r = ~id; } out[id] = r; }
CONSTANT uint table[8] = {3, 1, 4, 1, 5, 9, 2, 6}; CONSTANT struct { uchar a; ushort b[3]; } mixed[2] = {{7, {300, 301, 302}}, {9, {65535, 2, 1}}};
KERNEL(tables) { out[id] = table[in[id] & 7] * 100 + mixed[id & 1].b[in[id] % 3] + mixed[in[id] >> 5 & 1].a; }
KERNEL(memory) { uint a[16]; uchar b[16]; for (uint i = 0; i < 16; i++) { a[i] = in[id + i]; b[i] = (uchar)(in[id] >> i); } for (uint i = 0; i < 16; i++) { uint k = a[i] & 15; uint t = a[k]; a[k] = a[i] + b[k]; a[i] = t; b[k] ^= (uchar)i; } uint s = 0; for (uint i = 0; i < 16; i++) s = s * 31 + a[i] + b[i]; out[id] = s; }
KERNEL(vectors) { uint4 v = {in[id], in[id + 1], in[id + 2], in[id + 3]}; uchar4 b = __builtin_convertvector(v, uchar4); v = v.wzyx * 3 + (v >> 5); v[in[id] & 3] ^= 0xff; uint4 m = (uint4)(v > 0x80000000u) & 1; out[id] = v.x ^ v.y + v.z ^ v.w + m.x + m.w * 2 + b.x * b.w; }
KERNEL(reals) { float a = (float)(in[id] >> 12), b = (float)(int)(in[id + 1] >> 16) - 20000.0f; float4 v = {a, b, 2, 1}; v = v * 0.5f - v.yxwz; float r = v.x + v.y * 0.25f; int k = r > -100000000.0f && r < 100000000.0f ? (int)r : 5; out[id] = (uint)k + (a < b) * 7 + (a != a) * 100; }
KERNEL(halves) { _Float16 a = (_Float16)(float)(in[id] & 1023), b = (_Float16)0.25f; a = a * b + (_Float16)3; union { _Float16 h; ushort u; } x = {a}; out[id] = x.u | (uint)(float)(a > (_Float16)100) << 16; }
KERNEL(copies) { typedef struct { uint a[5]; uchar b[6]; } big; DEVICE uchar *to = (DEVICE uchar *)(out + id * 8); big x = *(const DEVICE big *)(in + id); x.b[2] = (uchar)id; x.a[1] += 3; *(DEVICE big *)to = x; }
