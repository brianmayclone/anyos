// The standard library of the Metal shading language, written for MXE after the
// public description of the language. Programs include it as <metal_stdlib>. The
// functions named air.* are known to ../metal/air.cpp.
//
// All memory looks alike here: device, constant and thread add nothing to a type.
// ../msl/shell.cpp tells the translator where a pointer leads.
#pragma once
#pragma clang system_header
#define __METAL_VERSION__ 320
#define __METAL__ 1
#define __METAL_MACOS__ 1
#define __HAVE_BICUBIC_FILTERING__ 0
#define device
#define thread
#define ray_data
#define object_data
#define constant const
// Values of function constants. The file mxe_values has those that the program gave.
template <int N> struct mxe_given { static constexpr bool known = false; };
template <int N> struct mxe_value { template <class T> constexpr operator T() const { if constexpr (mxe_given<N>::known) return T(mxe_given<N>::value()); else return T(0); } };
#define is_function_constant_defined(x) mxe_given_##x
#define threadgroup __attribute__((annotate("threadgroup")))
#define threadgroup_imageblock
#define vertex __attribute__((annotate("vertex")))
#define fragment __attribute__((annotate("fragment")))
#define kernel __attribute__((annotate("kernel")))
#define _IN inline __attribute__((always_inline))
#define _AIR(n) __asm(n) __attribute__((const, nothrow))
#define _DO(n) __asm(n) __attribute__((nothrow))

typedef unsigned char uchar; typedef unsigned short ushort; typedef unsigned int uint; typedef unsigned long ulong;
typedef __SIZE_TYPE__ size_t; typedef __PTRDIFF_TYPE__ ptrdiff_t;
typedef signed char int8_t; typedef short int16_t; typedef int int32_t; typedef long int64_t; typedef uchar uint8_t; typedef ushort uint16_t; typedef uint uint32_t; typedef ulong uint64_t; typedef ulong uintptr_t; typedef long intptr_t;
#define _VECTORS(t, n) typedef t n##2 __attribute__((ext_vector_type(2))); typedef t n##3 __attribute__((ext_vector_type(3))); typedef t n##4 __attribute__((ext_vector_type(4)));
_VECTORS(bool, bool) _VECTORS(signed char, char) _VECTORS(uchar, uchar) _VECTORS(short, short) _VECTORS(ushort, ushort) _VECTORS(int, int) _VECTORS(uint, uint) _VECTORS(long, long) _VECTORS(ulong, ulong) _VECTORS(half, half) _VECTORS(float, float)
#undef _VECTORS
#define INFINITY __builtin_inff()
#define NAN __builtin_nanf("")
#define HUGE_VALF __builtin_inff()
#define FLT_MAX 0x1.fffffep127f
#define FLT_MIN 0x1.0p-126f
#define FLT_EPSILON 0x1.0p-23f
#define FLT_DIG 6
#define FLT_MANT_DIG 24
#define HALF_MAX 0x1.ffcp15h
#define HALF_MIN 0x1.0p-14h
#define HALF_EPSILON 0x1.0p-10h
#define MAXFLOAT FLT_MAX
#define MAXHALF HALF_MAX
#define CHAR_BIT 8
#define SCHAR_MAX 127
#define UCHAR_MAX 255
#define SHRT_MAX 32767
#define SHRT_MIN (-32768)
#define USHRT_MAX 65535
#define INT_MAX 2147483647
#define INT_MIN (-2147483647 - 1)
#define UINT_MAX 4294967295u
#define M_E_F 2.71828182845904523536028747135266250f
#define M_LOG2E_F 1.44269504088896340735992468100189214f
#define M_LOG10E_F 0.434294481903251827651128918916605082f
#define M_LN2_F 0.693147180559945309417232121458176568f
#define M_LN10_F 2.30258509299404568401799145468436421f
#define M_PI_F 3.14159265358979323846264338327950288f
#define M_PI_2_F 1.57079632679489661923132169163975144f
#define M_PI_4_F 0.785398163397448309615660845819875721f
#define M_1_PI_F 0.318309886183790671537767526745028724f
#define M_2_PI_F 0.636619772367581343075535053490057448f
#define M_2_SQRTPI_F 1.12837916709551257389615890312154517f
#define M_SQRT2_F 1.41421356237309504880168872420969808f
#define M_SQRT1_2_F 0.707106781186547524400844362104849039f
#define M_PI_H 3.14159265358979323846264338327950288h
#define M_PI_2_H 1.57079632679489661923132169163975144h
#define M_1_PI_H 0.318309886183790671537767526745028724h
#define M_SQRT2_H 1.41421356237309504880168872420969808h

namespace metal {
// ---- types
template <bool, class T = void> struct enable_if {}; template <class T> struct enable_if<true, T> { typedef T type; }; template <bool B, class T = void> using enable_if_t = typename enable_if<B, T>::type;
template <class T, T V> struct integral_constant { static constexpr T value = V; typedef T value_type; constexpr operator T() const { return V; } }; typedef integral_constant<bool, true> true_type; typedef integral_constant<bool, false> false_type;
template <class A, class B> struct is_same : false_type {}; template <class A> struct is_same<A, A> : true_type {}; template <class A, class B> constexpr bool is_same_v = is_same<A, B>::value;
template <bool C, class A, class B> struct conditional { typedef A type; }; template <class A, class B> struct conditional<false, A, B> { typedef B type; }; template <bool C, class A, class B> using conditional_t = typename conditional<C, A, B>::type;
template <class T> struct remove_cv { typedef T type; }; template <class T> struct remove_cv<const T> { typedef T type; }; template <class T> struct remove_cv<volatile T> { typedef T type; }; template <class T> struct remove_cv<const volatile T> { typedef T type; }; template <class T> using remove_cv_t = typename remove_cv<T>::type;
template <class T> struct remove_reference { typedef T type; }; template <class T> struct remove_reference<T &> { typedef T type; }; template <class T> struct remove_reference<T &&> { typedef T type; }; template <class T> using remove_reference_t = typename remove_reference<T>::type;
template <class T> struct _parts { typedef T type; enum { count = 1 }; }; template <class T, int N> struct _parts<T __attribute__((ext_vector_type(N)))> { typedef T type; enum { count = N }; };
template <class T> struct make_scalar { typedef typename _parts<T>::type type; }; template <class T> using make_scalar_t = typename make_scalar<T>::type;
template <class T> struct is_floating_point : integral_constant<bool, is_same_v<remove_cv_t<T>, float> || is_same_v<remove_cv_t<T>, half>> {}; template <class T> struct is_integral : integral_constant<bool, __is_integral(T)> {}; template <class T> struct is_signed : integral_constant<bool, __is_signed(T)> {}; template <class T> struct is_unsigned : integral_constant<bool, __is_unsigned(T)> {};
template <class T> constexpr bool is_floating_point_v = is_floating_point<T>::value; template <class T> constexpr bool is_integral_v = is_integral<T>::value;
template <class T> struct is_arithmetic : integral_constant<bool, is_floating_point<T>::value || is_integral<T>::value> {}; template <class T> struct is_scalar : is_arithmetic<T> {}; template <class T> struct is_vector : integral_constant<bool, (_parts<T>::count > 1)> {};
template <class A, class B> struct is_convertible : integral_constant<bool, __is_convertible(A, B)> {}; template <class T> struct is_enum : integral_constant<bool, __is_enum(T)> {}; template <class T> struct underlying_type { typedef __underlying_type(T) type; }; template <class T> using underlying_type_t = typename underlying_type<T>::type;
template <class T> T &&declval(); template <class T> _IN remove_reference_t<T> &&move(T &&t) { return static_cast<remove_reference_t<T> &&>(t); }
template <class T, int N> struct _vec { typedef T type __attribute__((ext_vector_type(N))); }; template <class T> struct _vec<T, 1> { typedef T type; }; template <class T, int N> using vec = typename _vec<T, N>::type;
template <class T> using _truth = vec<bool, _parts<T>::count>; template <class T, class U> using _like = vec<U, _parts<T>::count>;

/// A vector without gaps, for memory. Works as the vector otherwise.
template <class T, int N> struct packed_vec {
  T _v[N]; typedef vec<T, N> V;
  packed_vec() = default; _IN packed_vec(V v) { for (int i = 0; i < N; i++) _v[i] = v[i]; } _IN explicit packed_vec(T s) { for (int i = 0; i < N; i++) _v[i] = s; }
  template <class A, class B, class... R> _IN packed_vec(A a, B b, R... r) : packed_vec(V(a, b, r...)) {}
  _IN operator V() const { V v; for (int i = 0; i < N; i++) v[i] = _v[i]; return v; }
  _IN T &operator[](int i) { return _v[i]; } _IN const T &operator[](int i) const { return _v[i]; }
#define _SET(o) _IN packed_vec &operator o(V v) { V m = *this; m o v; return *this = packed_vec(m); }
  _SET(+=) _SET(-=) _SET(*=) _SET(/=)
#undef _SET
  __declspec(property(get = _x, put = _px)) T x; __declspec(property(get = _y, put = _py)) T y; __declspec(property(get = _z, put = _pz)) T z; __declspec(property(get = _w, put = _pw)) T w; __declspec(property(get = _x, put = _px)) T r; __declspec(property(get = _y, put = _py)) T g; __declspec(property(get = _z, put = _pz)) T b; __declspec(property(get = _w, put = _pw)) T a;
  __declspec(property(get = _xy)) vec<T, 2> xy; __declspec(property(get = _xyz)) vec<T, 3> xyz; __declspec(property(get = _xyz)) vec<T, 3> rgb;
  _IN T _x() const { return _v[0]; } _IN T _y() const { return _v[1]; } _IN T _z() const { return _v[2]; } _IN T _w() const { return _v[3]; } _IN void _px(T s) { _v[0] = s; } _IN void _py(T s) { _v[1] = s; } _IN void _pz(T s) { _v[2] = s; } _IN void _pw(T s) { _v[3] = s; }
  _IN vec<T, 2> _xy() const { return vec<T, 2>(_v[0], _v[1]); } _IN vec<T, 3> _xyz() const { return vec<T, 3>(_v[0], _v[1], _v[2]); }
};
#define _OP(o) template <class T, int N> _IN vec<T, N> operator o(packed_vec<T, N> a, packed_vec<T, N> b) { return vec<T, N>(a) o vec<T, N>(b); } template <class T, int N> _IN vec<T, N> operator o(packed_vec<T, N> a, T b) { return vec<T, N>(a) o b; } template <class T, int N> _IN vec<T, N> operator o(T a, packed_vec<T, N> b) { return a o vec<T, N>(b); }
_OP(+) _OP(-) _OP(*) _OP(/)
#undef _OP
#define _PACK(t, n) typedef packed_vec<t, 2> packed_##n##2; typedef packed_vec<t, 3> packed_##n##3; typedef packed_vec<t, 4> packed_##n##4;
_PACK(signed char, char) _PACK(uchar, uchar) _PACK(short, short) _PACK(ushort, ushort) _PACK(int, int) _PACK(uint, uint) _PACK(half, half) _PACK(float, float) _PACK(long, long) _PACK(ulong, ulong) _PACK(bool, bool)
#undef _PACK

template <class To, class From> _IN To as_type(From f) { static_assert(sizeof(To) == sizeof(From), "as_type needs types of the same size"); return __builtin_bit_cast(To, f); }

template <class T, size_t N> struct array {
  T _a[N]; _IN T &operator[](size_t i) { return _a[i]; } _IN constexpr const T &operator[](size_t i) const { return _a[i]; } _IN constexpr size_t size() const { return N; } _IN constexpr bool empty() const { return !N; }
  _IN T *data() { return _a; } _IN const T *data() const { return _a; } _IN T *begin() { return _a; } _IN T *end() { return _a + N; } _IN const T *begin() const { return _a; } _IN const T *end() const { return _a + N; } _IN T &front() { return _a[0]; } _IN T &back() { return _a[N - 1]; }
};
template <class T> struct array_ref { const T *_a; size_t _n; template <size_t N> _IN array_ref(const array<T, N> &a) : _a(a._a), _n(N) {} _IN const T &operator[](size_t i) const { return _a[i]; } _IN size_t size() const { return _n; } };
template <class A, class B> struct pair { A first; B second; }; template <class A, class B> _IN pair<A, B> make_pair(A a, B b) { return {a, b}; }
template <class T> struct numeric_limits;
#define _LIMITS(t, lo, hi, small, eps) template <> struct numeric_limits<t> { static constexpr t max() { return hi; } static constexpr t lowest() { return lo; } static constexpr t min() { return small; } static constexpr t epsilon() { return eps; } static constexpr t infinity() { return t(__builtin_inff()); } static constexpr t quiet_NaN() { return t(__builtin_nanf("")); } };
_LIMITS(float, -FLT_MAX, FLT_MAX, FLT_MIN, FLT_EPSILON) _LIMITS(half, -HALF_MAX, HALF_MAX, HALF_MIN, HALF_EPSILON)
#undef _LIMITS
#define _LIMITS(t, lo, hi) template <> struct numeric_limits<t> { static constexpr t max() { return hi; } static constexpr t lowest() { return lo; } static constexpr t min() { return lo; } };
_LIMITS(char, -128, 127) _LIMITS(uchar, 0, 255) _LIMITS(short, SHRT_MIN, SHRT_MAX) _LIMITS(ushort, 0, USHRT_MAX) _LIMITS(int, INT_MIN, INT_MAX) _LIMITS(uint, 0, UINT_MAX)
#undef _LIMITS

// ---- mathematics
#define _REAL(M, ...) M(float, f32, __VA_ARGS__) M(float2, v2f32, __VA_ARGS__) M(float3, v3f32, __VA_ARGS__) M(float4, v4f32, __VA_ARGS__) M(half, f16, __VA_ARGS__) M(half2, v2f16, __VA_ARGS__) M(half3, v3f16, __VA_ARGS__) M(half4, v4f16, __VA_ARGS__)
#define _WHOLE4(M, t, s, b, ...) M(t, s.b, __VA_ARGS__) M(t##2, s.v2##b, __VA_ARGS__) M(t##3, s.v3##b, __VA_ARGS__) M(t##4, s.v4##b, __VA_ARGS__)
#define _WHOLE(M, ...) _WHOLE4(M, char, s, i8, __VA_ARGS__) _WHOLE4(M, uchar, u, i8, __VA_ARGS__) _WHOLE4(M, short, s, i16, __VA_ARGS__) _WHOLE4(M, ushort, u, i16, __VA_ARGS__) _WHOLE4(M, int, s, i32, __VA_ARGS__) _WHOLE4(M, uint, u, i32, __VA_ARGS__) _WHOLE4(M, long, s, i64, __VA_ARGS__) _WHOLE4(M, ulong, u, i64, __VA_ARGS__)
#define _F1(t, s, n) t n(t) _AIR("air.fast_" #n "." #s);
#define _F2(t, s, n) t n(t, t) _AIR("air.fast_" #n "." #s);
#define _F3(t, s, n) t n(t, t, t) _AIR("air.fast_" #n "." #s);
#define _T1(t, s, n) _truth<t> n(t) _AIR("air." #n "." #s);
_REAL(_F1, acos) _REAL(_F1, acosh) _REAL(_F1, asin) _REAL(_F1, asinh) _REAL(_F1, atan) _REAL(_F1, atanh) _REAL(_F1, ceil) _REAL(_F1, cos) _REAL(_F1, cosh) _REAL(_F1, cospi) _REAL(_F1, exp) _REAL(_F1, exp2) _REAL(_F1, exp10) _REAL(_F1, fabs) _REAL(_F1, floor) _REAL(_F1, fract) _REAL(_F1, log) _REAL(_F1, log2) _REAL(_F1, log10) _REAL(_F1, rint) _REAL(_F1, round) _REAL(_F1, rsqrt) _REAL(_F1, saturate) _REAL(_F1, sign) _REAL(_F1, sin) _REAL(_F1, sinh) _REAL(_F1, sinpi) _REAL(_F1, sqrt) _REAL(_F1, tan) _REAL(_F1, tanh) _REAL(_F1, tanpi) _REAL(_F1, trunc)
_REAL(_F2, atan2) _REAL(_F2, fmax) _REAL(_F2, fmin) _REAL(_F2, pow) _REAL(_F2, powr) _REAL(_F2, step) _REAL(_F3, mix) _REAL(_F3, smoothstep) _REAL(_F3, clamp) _REAL(_F3, fma)
_REAL(_T1, isnan) _REAL(_T1, isinf)
#define _EDGE(t, s, _) t dfdx(t) _DO("air.dfdx." #s); t dfdy(t) _DO("air.dfdy." #s); t fwidth(t) _DO("air.fwidth." #s);
_REAL(_EDGE, )
#define _MORE(t, s, _) _IN t abs(t a) { return fabs(a); } _IN t max(t a, t b) { return fmax(a, b); } _IN t min(t a, t b) { return fmin(a, b); } _IN t fmod(t a, t b) { return a - b * trunc(a / b); } _IN t fdim(t a, t b) { return fmax(a - b, t(0)); } _IN t copysign(t a, t b) { return __builtin_elementwise_copysign(a, b); } \
  _IN t max3(t a, t b, t c) { return fmax(a, fmax(b, c)); } _IN t min3(t a, t b, t c) { return fmin(a, fmin(b, c)); } _IN t median3(t a, t b, t c) { return fmax(fmin(a, b), fmin(fmax(a, b), c)); } _IN t sincos(t a, t &c) { c = cos(a); return sin(a); } _IN t modf(t a, t &w) { w = trunc(a); return a - w; } _IN _truth<t> isfinite(t a) { return !(isnan(a)) & !(isinf(a)); }
_REAL(_MORE, )
#define _MIXED(t, e) _IN t mix(t a, t b, e c) { return mix(a, b, t(c)); } _IN t clamp(t a, e b, e c) { return clamp(a, t(b), t(c)); } _IN t smoothstep(e a, e b, t c) { return smoothstep(t(a), t(b), c); } _IN t step(e a, t b) { return step(t(a), b); }
_MIXED(float2, float) _MIXED(float3, float) _MIXED(float4, float) _MIXED(half2, half) _MIXED(half3, half) _MIXED(half4, half)
#define _I1(t, s, n) t n(t) _AIR("air." #n "." #s);
#define _I2(t, s, n) t n(t, t) _AIR("air." #n "." #s);
#define _I3(t, s, n) t n(t, t, t) _AIR("air." #n "." #s);
_WHOLE(_I1, abs) _WHOLE(_I2, max) _WHOLE(_I2, min) _WHOLE(_I3, clamp) _WHOLE(_I1, popcount) _WHOLE4(_I1, int, s, i32, reverse_bits) _WHOLE4(_I1, uint, u, i32, reverse_bits) _WHOLE4(_I2, int, s, i32, mul_hi) _WHOLE4(_I2, uint, u, i32, mul_hi)
#define mulhi mul_hi
#define _BITS(t, s, _) t extract_bits(t, uint, uint) _AIR("air.extract_bits." #s); t insert_bits(t, t, uint, uint) _AIR("air.insert_bits." #s);
_WHOLE4(_BITS, int, s, i32, ) _WHOLE4(_BITS, uint, u, i32, )
#define _REST(t, s, _) _IN t absdiff(t a, t b) { return max(a, b) - min(a, b); } _IN t rotate(t a, t b) { const int n = sizeof(make_scalar_t<t>) * 8; typedef _like<t, conditional_t<sizeof(make_scalar_t<t>) == 4, uint, conditional_t<sizeof(make_scalar_t<t>) == 2, ushort, conditional_t<sizeof(make_scalar_t<t>) == 1, uchar, ulong>>>> U; U u = U(a), k = U(b) & U(n - 1); return t((u << k) | (u >> ((U(n) - k) & U(n - 1)))); } _IN t mad24(t a, t b, t c) { return a * b + c; } _IN t mul24(t a, t b) { return a * b; } _IN t max3(t a, t b, t c) { return max(a, max(b, c)); } _IN t min3(t a, t b, t c) { return min(a, min(b, c)); }
_WHOLE(_REST, )
// Small numbers would be calculated with 32 bits, so they are brought back into their limits here.
template <class T, class L = _like<T, int>> _IN T _within(L v) { typedef make_scalar_t<T> R; const bool sign = R(-1) < R(0); const int n = sizeof(R) * 8; return T(clamp(v, L(sign ? -(1 << (n - 1)) : 0), L((1 << (sign ? n - 1 : n)) - 1))); }
template <class T, bool small = sizeof(make_scalar_t<T>) < 4> struct _limited { _IN static T add(T a, T b) { return __builtin_elementwise_add_sat(a, b); } _IN static T sub(T a, T b) { return __builtin_elementwise_sub_sat(a, b); } };
template <class T> struct _limited<T, true> { typedef _like<T, int> L; _IN static T add(T a, T b) { return _within<T>(L(a) + L(b)); } _IN static T sub(T a, T b) { return _within<T>(L(a) - L(b)); } };
#define _COUNT(t, s, _) _IN t clz(t v) { const int n = sizeof(make_scalar_t<t>) * 8; for (int i = 1; i < n; i *= 2) v |= (v >> t(i)) & t((ulong(1) << (n - i)) - 1); return t(n) - popcount(v); } _IN t ctz(t v) { return popcount(t(~v & (v - t(1)))); } \
  _IN t addsat(t a, t b) { return _limited<t>::add(a, b); } _IN t subsat(t a, t b) { return _limited<t>::sub(a, b); } _IN t hadd(t a, t b) { return (a & b) + ((a ^ b) >> t(1)); } _IN t rhadd(t a, t b) { return (a | b) - ((a ^ b) >> t(1)); }
_WHOLE(_COUNT, )
#define _HIGH(t, s, _) _IN t madhi(t a, t b, t c) { return mul_hi(a, b) + c; }
_WHOLE4(_HIGH, int, s, i32, ) _WHOLE4(_HIGH, uint, u, i32, )
#define _LAST(t, s, _) _IN t divide(t a, t b) { return a / b; } _IN t fmax3(t a, t b, t c) { return fmax(a, fmax(b, c)); } _IN t fmin3(t a, t b, t c) { return fmin(a, fmin(b, c)); } _IN t fmedian3(t a, t b, t c) { return median3(a, b, c); } _IN _truth<t> isunordered(t a, t b) { return isnan(a) | isnan(b); } _IN _truth<t> isordered(t a, t b) { return !(isnan(a)) & !(isnan(b)); } \
  _IN _truth<t> signbit(t a) { return copysign(t(1), a) < t(0); } _IN _truth<t> isnormal(t a) { return isfinite(a) & (fabs(a) >= t(numeric_limits<make_scalar_t<t>>::min())); }
_REAL(_LAST, )
_IN int ilogb(float a) { return int(as_type<uint>(a) >> 23 & 255) - 127; } _IN int ilogb(half a) { return ilogb(float(a)); }
#define _MAD(t, s, _) _IN t mad(t a, t b, t c) { return a * b + c; }
_REAL(_MAD, )
#define _ANY(n) bool any(bool##n) _AIR("air.any.v" #n "i1"); bool all(bool##n) _AIR("air.all.v" #n "i1");
_ANY(2) _ANY(3) _ANY(4) _IN bool any(bool b) { return b; } _IN bool all(bool b) { return b; }
template <class T> _IN T select(T a, T b, _truth<T> c) { return c ? b : a; } template <class T> _IN enable_if_t<(_parts<T>::count > 1), T> select(T a, T b, bool c) { return c ? b : a; }
// One of the values may be a number for all parts.
template <class T, class = enable_if_t<(_parts<T>::count > 1)>> _IN T select(make_scalar_t<T> a, T b, _truth<T> c) { return c ? b : T(a); } template <class T, class = enable_if_t<(_parts<T>::count > 1)>> _IN T select(T a, make_scalar_t<T> b, _truth<T> c) { return c ? T(b) : a; }
template <class T, class = enable_if_t<(_parts<T>::count > 1)>> _IN T select(make_scalar_t<T> a, T b, bool c) { return c ? b : T(a); } template <class T, class = enable_if_t<(_parts<T>::count > 1)>> _IN T select(T a, make_scalar_t<T> b, bool c) { return c ? T(b) : a; }
// Numbers taken apart into 0.5 <= |m| < 1 and a power of two, and put together again.
_IN float _power(int n) { return as_type<float>((n + 127) << 23); }
_IN float ldexp(float x, int n) { n = clamp(n, -378, 381); int a = n / 3, b = (n - a) / 2; return x * _power(a) * _power(b) * _power(n - a - b); }
_IN float frexp(float x, int &n) {
  int bits = as_type<int>(x), small = (bits & 0x7f800000) == 0 ? 25 : 0; if (small) bits = as_type<int>(x * 0x1p25f);
  if (x == 0 || (bits & 0x7f800000) == 0x7f800000 || (bits & 0x7f800000) == 0) { n = 0; return x; }
  n = ((bits >> 23) & 255) - 126 - small; return as_type<float>((bits & ~0x7f800000) | 0x3f000000);
}
_IN half ldexp(half x, int n) { return half(ldexp(float(x), n)); } _IN half frexp(half x, int &n) { return half(frexp(float(x), n)); }
template <class T> _IN enable_if_t<(_parts<T>::count > 1), T> ldexp(T x, _like<T, int> n) { for (int i = 0; i < _parts<T>::count; i++) x[i] = ldexp(x[i], n[i]); return x; }
template <class T> _IN enable_if_t<(_parts<T>::count > 1), T> frexp(T x, _like<T, int> &n) { for (int i = 0; i < _parts<T>::count; i++) { int e; x[i] = frexp(x[i], e); n[i] = e; } return x; }
#define _GEOMETRY(t, e, s) e dot(t, t) _AIR("air.fast_dot." #s); _IN e length_squared(t a) { return dot(a, a); } _IN e length(t a) { return sqrt(dot(a, a)); } _IN e distance(t a, t b) { return length(a - b); } _IN e distance_squared(t a, t b) { return dot(a - b, a - b); } _IN t normalize(t a) { return a * rsqrt(dot(a, a)); } \
  _IN t faceforward(t n, t i, t r) { return dot(r, i) < 0 ? n : -n; } _IN t reflect(t i, t n) { return i - e(2) * dot(n, i) * n; } _IN t refract(t i, t n, e q) { e d = dot(n, i), k = e(1) - q * q * (e(1) - d * d); return k < 0 ? t(0) : q * i - (q * d + sqrt(k)) * n; }
_GEOMETRY(float2, float, v2f32) _GEOMETRY(float3, float, v3f32) _GEOMETRY(float4, float, v4f32) _GEOMETRY(half2, half, v2f16) _GEOMETRY(half3, half, v3f16) _GEOMETRY(half4, half, v4f16)
_IN float length(float a) { return fabs(a); } _IN float distance(float a, float b) { return fabs(a - b); } _IN float3 cross(float3 a, float3 b) { return a.yzx * b.zxy - a.zxy * b.yzx; } _IN half3 cross(half3 a, half3 b) { return a.yzx * b.zxy - a.zxy * b.yzx; }
#define _SAME(n) using metal::n;
namespace fast { _SAME(acos) _SAME(asin) _SAME(atan) _SAME(atan2) _SAME(ceil) _SAME(clamp) _SAME(cos) _SAME(cosh) _SAME(distance) _SAME(dot) _SAME(exp) _SAME(exp2) _SAME(exp10) _SAME(fabs) _SAME(abs) _SAME(floor) _SAME(fmax) _SAME(fmin) _SAME(fmod) _SAME(fract) _SAME(frexp) _SAME(ldexp) _SAME(length) _SAME(log) _SAME(log2) _SAME(log10) _SAME(max) _SAME(min) _SAME(mix) _SAME(normalize) _SAME(pow) _SAME(powr) _SAME(rint) _SAME(round) _SAME(rsqrt) _SAME(saturate) _SAME(sign) _SAME(sin) _SAME(sincos) _SAME(sinh) _SAME(smoothstep) _SAME(sqrt) _SAME(step) _SAME(tan) _SAME(tanh) _SAME(trunc) }
namespace precise { using namespace fast; }
#undef _SAME

// ---- the upper half of a float, to store numbers of a wide range in 16 bits
struct bfloat {
  ushort _bits; bfloat() = default;
  _IN bfloat(float f) { uint b = as_type<uint>(f); _bits = f == f ? ushort((b + 0x7fff + ((b >> 16) & 1)) >> 16) : ushort(b >> 16 | 0x40); }
  _IN operator float() const { return as_type<float>(uint(_bits) << 16); }
};
template <int N> struct _bfloats {
  bfloat _v[N == 3 ? 4 : N]; _bfloats() = default;
  _IN _bfloats(vec<float, N> f) { for (int i = 0; i < N; i++) _v[i] = bfloat(f[i]); } _IN operator vec<float, N>() const { vec<float, N> f; for (int i = 0; i < N; i++) f[i] = _v[i]; return f; }
  _IN bfloat &operator[](int i) { return _v[i]; } _IN bfloat operator[](int i) const { return _v[i]; }
};
typedef _bfloats<2> bfloat2; typedef _bfloats<3> bfloat3; typedef _bfloats<4> bfloat4;

// ---- matrices, by columns
template <class T, int R> struct _column { vec<T, R> v; template <class A, class B, class... M> _IN _column(A a, B b, M... m) : v(vec<T, R>(a, b, m...)) {} };  // {1, 0, 0, 0}
template <class T, int C, int R> struct matrix {
  typedef vec<T, R> V; V columns[C]; matrix() = default;
  _IN void _fill(int) {} template <class A, class... M> _IN void _fill(int i, A a, M... m) { columns[i / R][i % R] = T(a); _fill(i + 1, m...); }
  _IN explicit matrix(T s) { for (int c = 0; c < C; c++) for (int r = 0; r < R; r++) columns[c][r] = c == r ? s : T(0); }
  template <class... A> _IN enable_if_t<sizeof...(A) + 2 == C && C != 2, void> _set(V a, V b, A... m) { V all[] = {a, b, m...}; for (int i = 0; i < C; i++) columns[i] = all[i]; }
  _IN matrix(V a, V b) { static_assert(C == 2, "two columns"); columns[0] = a; columns[1] = b; } _IN matrix(V a, V b, V c) { static_assert(C == 3, "three columns"); columns[0] = a; columns[1] = b; columns[2] = c; } _IN matrix(V a, V b, V c, V d) { static_assert(C == 4, "four columns"); columns[0] = a; columns[1] = b; columns[2] = c; columns[3] = d; }
  typedef _column<T, R> L; _IN matrix(L a, L b) { columns[0] = a.v; columns[1] = b.v; } _IN matrix(L a, L b, L c) { columns[0] = a.v; columns[1] = b.v; columns[2] = c.v; } _IN matrix(L a, L b, L c, L d) { columns[0] = a.v; columns[1] = b.v; columns[2] = c.v; columns[3] = d.v; }
  template <class A, class... M, class = enable_if_t<sizeof...(M) + 1 == C * R && is_arithmetic<A>::value>> _IN matrix(A a, M... m) { _fill(0, a, m...); }
  template <class U> _IN explicit matrix(const matrix<U, C, R> &m) { for (int i = 0; i < C; i++) columns[i] = V(m.columns[i]); }
  _IN V &operator[](int i) { return columns[i]; } _IN const V &operator[](int i) const { return columns[i]; }
  _IN matrix &operator+=(const matrix &m) { for (int i = 0; i < C; i++) columns[i] += m.columns[i]; return *this; } _IN matrix &operator-=(const matrix &m) { for (int i = 0; i < C; i++) columns[i] -= m.columns[i]; return *this; } _IN matrix &operator*=(T s) { for (int i = 0; i < C; i++) columns[i] *= s; return *this; } _IN matrix &operator*=(const matrix<T, C, C> &m) { return *this = *this * m; }
};
template <class T, int C, int R> _IN matrix<T, C, R> operator+(matrix<T, C, R> a, const matrix<T, C, R> &b) { return a += b; } template <class T, int C, int R> _IN matrix<T, C, R> operator-(matrix<T, C, R> a, const matrix<T, C, R> &b) { return a -= b; } template <class T, int C, int R> _IN matrix<T, C, R> operator-(matrix<T, C, R> a) { for (int i = 0; i < C; i++) a.columns[i] = -a.columns[i]; return a; }
template <class T, int C, int R> _IN matrix<T, C, R> operator*(matrix<T, C, R> a, typename _vec<T, 1>::type s) { return a *= s; } template <class T, int C, int R> _IN matrix<T, C, R> operator*(typename _vec<T, 1>::type s, matrix<T, C, R> a) { return a *= s; }
template <class T, int C, int R> _IN vec<T, R> operator*(const matrix<T, C, R> &m, typename _vec<T, C>::type v) { vec<T, R> s = m.columns[0] * v[0]; for (int i = 1; i < C; i++) s += m.columns[i] * v[i]; return s; }
template <class T, int C, int R> _IN vec<T, C> operator*(typename _vec<T, R>::type v, const matrix<T, C, R> &m) { vec<T, C> s; for (int i = 0; i < C; i++) s[i] = dot(v, m.columns[i]); return s; }
template <class T, int C> _IN thread vec<T, C> &operator*=(thread vec<T, C> &v, const matrix<T, C, C> &m) { return v = v * m; }
template <class T, int C, int R, int K> _IN matrix<T, K, R> operator*(const matrix<T, C, R> &a, const matrix<T, K, C> &b) { matrix<T, K, R> m; for (int i = 0; i < K; i++) m.columns[i] = a * b.columns[i]; return m; }
template <class T, int C, int R> _IN bool operator==(const matrix<T, C, R> &a, const matrix<T, C, R> &b) { bool y = true; for (int i = 0; i < C; i++) y = y && all(a.columns[i] == b.columns[i]); return y; }
template <class T, int C, int R> _IN matrix<T, R, C> transpose(const matrix<T, C, R> &m) { matrix<T, R, C> t; for (int c = 0; c < C; c++) for (int r = 0; r < R; r++) t.columns[r][c] = m.columns[c][r]; return t; }
template <class T> _IN T determinant(const matrix<T, 2, 2> &m) { return m[0][0] * m[1][1] - m[1][0] * m[0][1]; } template <class T> _IN T determinant(const matrix<T, 3, 3> &m) { return dot(m[0], cross(m[1], m[2])); }
template <class T> _IN T determinant(const matrix<T, 4, 4> &m) { T s = 0; for (int i = 0; i < 4; i++) { matrix<T, 3, 3> k; for (int c = 1; c < 4; c++) for (int r = 0, n = 0; r < 4; r++) if (r != i) k[c - 1][n++] = m[c][r]; s += (i & 1 ? T(-1) : T(1)) * m[0][i] * determinant(k); } return s; }
#define _MATRICES(t) typedef matrix<t, 2, 2> t##2x2; typedef matrix<t, 2, 3> t##2x3; typedef matrix<t, 2, 4> t##2x4; typedef matrix<t, 3, 2> t##3x2; typedef matrix<t, 3, 3> t##3x3; typedef matrix<t, 3, 4> t##3x4; typedef matrix<t, 4, 2> t##4x2; typedef matrix<t, 4, 3> t##4x3; typedef matrix<t, 4, 4> t##4x4;
_MATRICES(float) _MATRICES(half)

// ---- colours in few bits
_IN float4 unpack_unorm4x8_to_float(uint v) { return float4(v & 255, v >> 8 & 255, v >> 16 & 255, v >> 24) / 255; } _IN float4 unpack_snorm4x8_to_float(uint v) { return max(float4(int4(int(v << 24) >> 24, int(v << 16) >> 24, int(v << 8) >> 24, int(v) >> 24)) / 127, float4(-1)); } _IN float2 unpack_unorm2x16_to_float(uint v) { return float2(v & 65535, v >> 16) / 65535; } _IN float2 unpack_snorm2x16_to_float(uint v) { return max(float2(int2(int(v << 16) >> 16, int(v) >> 16)) / 32767, float2(-1)); }
_IN half4 unpack_unorm4x8_to_half(uint v) { return half4(unpack_unorm4x8_to_float(v)); } _IN uint pack_float_to_unorm4x8(float4 c) { uint4 u = uint4(rint(saturate(c) * 255)); return u.x | u.y << 8 | u.z << 16 | u.w << 24; } _IN uint pack_half_to_unorm4x8(half4 c) { return pack_float_to_unorm4x8(float4(c)); } _IN uint pack_float_to_snorm4x8(float4 c) { uint4 u = uint4(int4(rint(clamp(c, -1.0f, 1.0f) * 127))) & 255; return u.x | u.y << 8 | u.z << 16 | u.w << 24; }
_IN float3 _to_srgb(float3 c) { c = saturate(c); return float3(c.x <= .0031308f ? c.x * 12.92f : 1.055f * pow(c.x, 1 / 2.4f) - .055f, c.y <= .0031308f ? c.y * 12.92f : 1.055f * pow(c.y, 1 / 2.4f) - .055f, c.z <= .0031308f ? c.z * 12.92f : 1.055f * pow(c.z, 1 / 2.4f) - .055f); }
_IN float _of_srgb(float c) { return c <= .04045f ? c / 12.92f : pow((c + .055f) / 1.055f, 2.4f); } _IN float4 unpack_unorm4x8_srgb_to_float(uint v) { float4 c = unpack_unorm4x8_to_float(v); return float4(_of_srgb(c.x), _of_srgb(c.y), _of_srgb(c.z), c.w); } _IN half4 unpack_unorm4x8_srgb_to_half(uint v) { return half4(unpack_unorm4x8_srgb_to_float(v)); }
_IN uint pack_float_to_srgb_unorm4x8(float4 c) { return pack_float_to_unorm4x8(float4(_to_srgb(c.xyz), c.w)); } _IN uint pack_half_to_srgb_unorm4x8(half4 c) { return pack_float_to_srgb_unorm4x8(float4(c)); } _IN uint pack_half_to_snorm4x8(half4 c) { return pack_float_to_snorm4x8(float4(c)); } _IN half4 unpack_snorm4x8_to_half(uint v) { return half4(unpack_snorm4x8_to_float(v)); }
_IN float4 unpack_unorm10a2_to_float(uint v) { return float4(v & 1023, v >> 10 & 1023, v >> 20 & 1023, (v >> 30) * 341) / 1023; } _IN half4 unpack_unorm10a2_to_half(uint v) { return half4(unpack_unorm10a2_to_float(v)); } _IN uint pack_float_to_unorm10a2(float4 c) { uint4 u = uint4(rint(saturate(c) * float4(1023, 1023, 1023, 3))); return u.x | u.y << 10 | u.z << 20 | u.w << 30; } _IN uint pack_half_to_unorm10a2(half4 c) { return pack_float_to_unorm10a2(float4(c)); }
_IN float3 unpack_unorm565_to_float(ushort v) { return float3(v >> 11, v >> 5 & 63, v & 31) / float3(31, 63, 31); } _IN half3 unpack_unorm565_to_half(ushort v) { return half3(unpack_unorm565_to_float(v)); } _IN ushort pack_float_to_unorm565(float3 c) { uint3 u = uint3(rint(saturate(c) * float3(31, 63, 31))); return ushort(u.x << 11 | u.y << 5 | u.z); } _IN ushort pack_half_to_unorm565(half3 c) { return pack_float_to_unorm565(float3(c)); }
_IN uint pack_float_to_unorm2x16(float2 c) { uint2 u = uint2(rint(saturate(c) * 65535)); return u.x | u.y << 16; } _IN uint pack_half_to_unorm2x16(half2 c) { return pack_float_to_unorm2x16(float2(c)); } _IN half2 unpack_unorm2x16_to_half(uint v) { return half2(unpack_unorm2x16_to_float(v)); } _IN half2 unpack_snorm2x16_to_half(uint v) { return half2(unpack_snorm2x16_to_float(v)); }
_IN uint pack_float_to_snorm2x16(float2 c) { uint2 u = uint2(int2(rint(clamp(c, -1.0f, 1.0f) * 32767))) & 65535; return u.x | u.y << 16; }

// ---- threads
enum class mem_flags : uint { mem_none = 0, mem_device = 1, mem_threadgroup = 2, mem_texture = 4, mem_threadgroup_imageblock = 8, mem_object_data = 16 }; constexpr mem_flags operator|(mem_flags a, mem_flags b) { return mem_flags(uint(a) | uint(b)); }
enum memory_order { memory_order_relaxed = 0, memory_order_seq_cst = 5 }; enum memory_scope { memory_scope_thread, memory_scope_simdgroup, memory_scope_threadgroup, memory_scope_device };
void _barrier(int, int) __asm("air.wg.barrier") __attribute__((convergent, nothrow)); _IN void threadgroup_barrier(mem_flags f) { _barrier(int(f), 1); } _IN void threadgroup_barrier(mem_flags f, memory_scope) { _barrier(int(f), 1); } _IN void simdgroup_barrier(mem_flags f) { _barrier(int(f), 1); }
void discard_fragment() _DO("air.discard_fragment");
template <class T> struct atomic { T _s; }; typedef atomic<int> atomic_int; typedef atomic<uint> atomic_uint; typedef atomic<bool> atomic_bool; typedef atomic<float> atomic_float;
#define _ATOMIC(t, s, b) t _load(const volatile t *, int, int, bool) _DO("air.atomic.global.load." #b); void _store(volatile t *, t, int, int, bool) _DO("air.atomic.global.store." #b); t _xchg(volatile t *, t, int, int, bool) _DO("air.atomic.global.xchg." #b);
_ATOMIC(int, s, i32) _ATOMIC(uint, u, i32) _ATOMIC(float, f, f32)
// The value before comes back. Changed only if it was the expected one.
#define _COMPARE(t, b) t _swap(volatile t *, t, t, int, int, int, bool) _DO("air.atomic.global.cmpxchg.weak." #b);
_COMPARE(int, i32) _COMPARE(uint, i32) _COMPARE(float, f32)
template <class T> _IN bool atomic_compare_exchange_weak_explicit(volatile atomic<T> *p, T *expected, T v, memory_order, memory_order) { T was = _swap(&p->_s, *expected, v, 0, 0, 2, true); bool same = as_type<uint>(was) == as_type<uint>(*expected); *expected = was; return same; }
#define _CHANGE(n, t, s) t _##n(volatile t *, t, int, int, bool) _DO("air.atomic.global." #n "." #s ".i32"); _IN t atomic_fetch_##n##_explicit(volatile atomic<t> *p, t v, memory_order) { return _##n(&p->_s, v, 0, 2, true); }
#define _CHANGES(n) _CHANGE(n, int, s) _CHANGE(n, uint, u)
_CHANGES(add) _CHANGES(sub) _CHANGES(min) _CHANGES(max) _CHANGES(and) _CHANGES(or) _CHANGES(xor)
template <class T> _IN T atomic_load_explicit(const volatile atomic<T> *p, memory_order) { return _load(&p->_s, 0, 2, true); } template <class T> _IN void atomic_store_explicit(volatile atomic<T> *p, T v, memory_order) { _store(&p->_s, v, 0, 2, true); } template <class T> _IN T atomic_exchange_explicit(volatile atomic<T> *p, T v, memory_order) { return _xchg(&p->_s, v, 0, 2, true); }

// ---- samplers: all settings are bits of one number, see textures.cpp
enum class coord { normalized, pixel }; enum class filter { nearest, linear, bicubic }; enum class mag_filter { nearest, linear, bicubic }; enum class min_filter { nearest, linear, bicubic }; enum class mip_filter { none, nearest, linear };
#define _ADDRESS { clamp_to_zero, clamp_to_edge, repeat, mirrored_repeat, clamp_to_border }
enum class address _ADDRESS; enum class s_address _ADDRESS; enum class t_address _ADDRESS; enum class r_address _ADDRESS; enum class border_color { transparent_black, opaque_black, opaque_white }; enum class compare_func { never, less, less_equal, greater, greater_equal, equal, not_equal, always, none };
struct max_anisotropy { int n; constexpr max_anisotropy(int i) : n(i) {} }; struct lod_clamp { float a, b; constexpr lod_clamp(float x, float y) : a(x), b(y) {} };
struct sampler {
  ulong _b; constexpr sampler() : _b(1ul << 63 | 0x7bfful << 40 | 8ul << 16 | 0111) { }
  static constexpr ulong _in(ulong b, int at, int n, ulong v) { return (b & ~(((1ul << n) - 1) << at)) | v << at; } static constexpr ulong _half(float f) { return __builtin_bit_cast(ushort, __fp16(f > 65504 ? 65504 : f)); }
  constexpr void _set(coord c) { _b = _in(_b, 15, 1, ulong(c)); } constexpr void _set(mag_filter f) { _b = _in(_b, 9, 2, ulong(f)); } constexpr void _set(min_filter f) { _b = _in(_b, 11, 2, ulong(f)); } constexpr void _set(mip_filter f) { _b = _in(_b, 13, 2, ulong(f)); } constexpr void _set(filter f) { _set(mag_filter(f)); _set(min_filter(f)); }
  constexpr void _set(s_address a) { _b = _in(_b, 0, 3, ulong(a)); } constexpr void _set(t_address a) { _b = _in(_b, 3, 3, ulong(a)); } constexpr void _set(r_address a) { _b = _in(_b, 6, 3, ulong(a)); } constexpr void _set(address a) { _set(s_address(a)); _set(t_address(a)); _set(r_address(a)); }
  constexpr void _set(border_color c) { _b = _in(_b, 56, 2, ulong(c)); } constexpr void _set(compare_func f) { _b = _in(_b, 16, 4, ulong(f)); } constexpr void _set(max_anisotropy m) { _b = _in(_b, 20, 4, ulong(m.n - 1)); } constexpr void _set(lod_clamp c) { _b = _in(_in(_b, 24, 16, _half(c.a)), 40, 16, _half(c.b)); }
  template <class A, class... R> constexpr sampler(A a, R... r) : _b(1ul << 63 | 0x7bfful << 40 | 8ul << 16 | 0111) { int all[] = {(_set(a), 0), (_set(r), 0)...}; (void)all; }
};

// ---- textures
enum class access { sample, read, write, read_write }; enum class component { x, y, z, w };
struct bias { float v; _IN explicit bias(float f) : v(f) {} }; struct level { float v; _IN explicit level(float f) : v(f) {} }; struct min_lod_clamp { float v; _IN explicit min_lod_clamp(float f) : v(f) {} };
struct _picture; typedef const _picture *_tex;
#define _SAMPLED(n, C, O) static V sample_##n(_tex, ulong, C, bool, O, bool, float, float, int) _DO("air.sample_texture_" #n S); static V sample_##n##_array(_tex, ulong, C, uint, bool, O, bool, float, float, int) _DO("air.sample_texture_" #n "_array" S);
#define _REACHED(n, C) static V read_##n(_tex, C, uint, int) _DO("air.read_texture_" #n S); static V read_##n##_array(_tex, C, uint, uint, int) _DO("air.read_texture_" #n "_array" S); static void write_##n(_tex, C, V, uint, int) _DO("air.write_texture_" #n S); static void write_##n##_array(_tex, C, uint, V, uint, int) _DO("air.write_texture_" #n "_array" S);
template <class T> struct _air;
#define _KIND(t) template <> struct _air<t> { typedef vec<t, 4> V; _SAMPLED(1d, float, int) _SAMPLED(2d, float2, int2) _SAMPLED(3d, float3, int3) _REACHED(1d, uint) _REACHED(2d, uint2) _REACHED(3d, uint3) static V read_2d_ms(_tex, uint2, uint, int) _DO("air.read_texture_2d_ms" S); static V read_2d_ms_array(_tex, uint2, uint, uint, int) _DO("air.read_texture_2d_ms_array" S); static V sample_cube(_tex, ulong, float3, bool, float, float, int) _DO("air.sample_texture_cube" S); };
#define S ".v4f32"
_KIND(float)
#undef S
#define S ".v4f16"
_KIND(half)
#undef S
#define S ".s.v4i32"
_KIND(int)
#undef S
#define S ".u.v4i32"
_KIND(uint)
#undef S
#define S ".s.v4i16"
_KIND(short)
#undef S
#define S ".u.v4i16"
_KIND(ushort)
#undef S
#define _SIZE(n) uint _##n(_tex, uint) _AIR("air.get_" #n "_texture_2d"); _IN uint n(uint l = 0) const { return _##n(_t, l); }
uint _width(_tex, uint) _AIR("air.get_width_texture_2d"); uint _height(_tex, uint) _AIR("air.get_height_texture_2d"); uint _depth(_tex, uint) _AIR("air.get_depth_texture_2d"); uint _layers(_tex) _AIR("air.get_array_size_texture_2d"); uint _levels(_tex) _AIR("air.get_num_mip_levels_texture_2d"); uint _samples(_tex) _AIR("air.get_num_samples_texture_2d_ms"); bool _none(_tex) _AIR("air.is_null_texture");
// Shape, its coordinates for sampling and reading, the type of an offset, and what it can tell about its size.
#define _TEXTURE(n, C, U, U16, O, SIZES) \
  template <class T, access A = access::sample> struct texture##n { _tex _t; typedef vec<T, 4> V; typedef _air<T> _a; \
    _IN V sample(sampler s, C c, O o = O(0)) const { return _a::sample_##n(_t, s._b, c, true, o, false, 0, 0, 0); } _IN V sample(sampler s, C c, bias b, O o = O(0)) const { return _a::sample_##n(_t, s._b, c, true, o, false, b.v, 0, 0); } _IN V sample(sampler s, C c, level l, O o = O(0)) const { return _a::sample_##n(_t, s._b, c, true, o, true, l.v, 0, 0); } \
    _IN V read(U c, uint l = 0) const { return _a::read_##n(_t, c, l, 0); } _IN V read(U16 c, ushort l = 0) const { return _a::read_##n(_t, U(c), l, 0); } _IN void write(V v, U c, uint l = 0) const { _a::write_##n(_t, c, v, l, 0); } _IN void write(V v, U16 c, ushort l = 0) const { _a::write_##n(_t, U(c), v, l, 0); } SIZES _IN uint get_num_mip_levels() const { return _levels(_t); } _IN void fence() const {} }; \
  template <class T, access A = access::sample> struct texture##n##_array { _tex _t; typedef vec<T, 4> V; typedef _air<T> _a; \
    _IN V sample(sampler s, C c, uint i, O o = O(0)) const { return _a::sample_##n##_array(_t, s._b, c, i, true, o, false, 0, 0, 0); } _IN V sample(sampler s, C c, uint i, bias b, O o = O(0)) const { return _a::sample_##n##_array(_t, s._b, c, i, true, o, false, b.v, 0, 0); } _IN V sample(sampler s, C c, uint i, level l, O o = O(0)) const { return _a::sample_##n##_array(_t, s._b, c, i, true, o, true, l.v, 0, 0); } \
    _IN V read(U c, uint i, uint l = 0) const { return _a::read_##n##_array(_t, c, i, l, 0); } _IN V read(U16 c, ushort i, ushort l = 0) const { return _a::read_##n##_array(_t, U(c), i, l, 0); } _IN void write(V v, U c, uint i, uint l = 0) const { _a::write_##n##_array(_t, c, i, v, l, 0); } _IN void write(V v, U16 c, ushort i, ushort l = 0) const { _a::write_##n##_array(_t, U(c), i, v, l, 0); } SIZES _IN uint get_array_size() const { return _layers(_t); } _IN uint get_num_mip_levels() const { return _levels(_t); } _IN void fence() const {} };
#define _W _IN uint get_width(uint l = 0) const { return _width(_t, l); }
#define _H _W _IN uint get_height(uint l = 0) const { return _height(_t, l); }
#define _D _H _IN uint get_depth(uint l = 0) const { return _depth(_t, l); }
_TEXTURE(1d, float, uint, ushort, int, _W) _TEXTURE(2d, float2, uint2, ushort2, int2, _H) _TEXTURE(3d, float3, uint3, ushort3, int3, _D)
template <class T, access A = access::sample> struct texturecube { _tex _t; typedef vec<T, 4> V; _IN V sample(sampler s, float3 c) const { return _air<T>::sample_cube(_t, s._b, c, false, 0, 0, 0); } _IN V sample(sampler s, float3 c, bias b) const { return _air<T>::sample_cube(_t, s._b, c, false, b.v, 0, 0); } _IN V sample(sampler s, float3 c, level l) const { return _air<T>::sample_cube(_t, s._b, c, true, l.v, 0, 0); } _H _IN uint get_num_mip_levels() const { return _levels(_t); } };
// Several samples for each pixel
template <class T, access A = access::read> struct texture2d_ms { _tex _t; typedef vec<T, 4> V; _IN V read(uint2 c, uint n) const { return _air<T>::read_2d_ms(_t, c, n, 0); } _IN V read(ushort2 c, ushort n) const { return _air<T>::read_2d_ms(_t, uint2(c), n, 0); } _H _IN uint get_num_samples() const { return _samples(_t); } };
template <class T, access A = access::read> struct texture2d_ms_array { _tex _t; typedef vec<T, 4> V; _IN V read(uint2 c, uint i, uint n) const { return _air<T>::read_2d_ms_array(_t, c, i, n, 0); } _IN V read(ushort2 c, ushort i, ushort n) const { return _air<T>::read_2d_ms_array(_t, uint2(c), i, n, 0); } _H _IN uint get_array_size() const { return _layers(_t); } _IN uint get_num_samples() const { return _samples(_t); } };
// The pixels of a thread group. Only kernels get one, see describe.cpp.
struct imageblock_layout_implicit {}; struct imageblock_layout_explicit {}; template <class T> struct imageblock_layout_imageblock_data {}; enum class imageblock_data_rate { color, sample };
template <class E, class L = imageblock_layout_implicit> struct imageblock {
  E *_at; ushort2 _size; uint _targets, _own; ushort2 _threads, _group; _tex _target[8];
  _IN ushort get_width() const { return _size.x; } _IN ushort get_height() const { return _size.y; } _IN ushort get_num_samples() const { return 1; } _IN ushort get_num_colors(ushort2) const { return 1; } _IN ushort get_color_coverage_mask(ushort2, ushort) const { return 1; }
  _IN E *data(ushort2 c) const { return _at + (uint(c.y) * uint(_size.x) + uint(c.x)); } _IN E *data(ushort2 c, ushort, imageblock_data_rate = imageblock_data_rate::color) const { return data(c); }
  _IN E read(ushort2 c) const { return *data(c); } _IN E read(ushort2 c, ushort, imageblock_data_rate = imageblock_data_rate::color) const { return *data(c); } _IN void write(E e, ushort2 c) const { *data(c) = e; } _IN void write(E e, ushort2 c, ushort, imageblock_data_rate = imageblock_data_rate::color) const { *data(c) = e; }
};
template <class T> _IN bool is_null_texture(T t) { return _none(t._t); }
#undef _W
#undef _H
#undef _D
#undef _SIZE
}  // namespace metal
using metal::as_type;
namespace simd = metal;
// The names of simd/simd.h, which programs share with their other sources.
#define _NAMED(t) typedef t##2 vector_##t##2, simd_##t##2; typedef t##3 vector_##t##3, simd_##t##3; typedef t##4 vector_##t##4, simd_##t##4;
_NAMED(float) _NAMED(half) _NAMED(int) _NAMED(uint) _NAMED(short) _NAMED(ushort) _NAMED(char) _NAMED(uchar)
#define _MATRIX(n) typedef metal::float##n matrix_float##n, simd_float##n; typedef metal::half##n matrix_half##n, simd_half##n;
_MATRIX(2x2) _MATRIX(2x3) _MATRIX(2x4) _MATRIX(3x2) _MATRIX(3x3) _MATRIX(3x4) _MATRIX(4x2) _MATRIX(4x3) _MATRIX(4x4)
#undef _NAMED
#undef _MATRIX
#define simd_make_float2 float2
#define simd_make_float3 float3
#define simd_make_float4 float4
