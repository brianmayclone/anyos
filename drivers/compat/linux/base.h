/* SPDX-License-Identifier: MIT
 * Small runtime for permissively licensed Linux drivers, written for anyOS.
 *
 * One worker thread owns a driver instance. It runs work items, timers and
 * the interrupt poll in turn, so locks only document intent. A wait inside
 * a callback keeps polling the device but never starts another work item.
 */
#pragma once
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef uint8_t u8, __u8; typedef uint16_t u16, __u16; typedef uint32_t u32, __u32; typedef uint64_t u64, __u64;
typedef int8_t s8, __s8; typedef int16_t s16, __s16; typedef int32_t s32, __s32; typedef int64_t s64, __s64;
typedef u16 __le16, __be16; typedef u32 __le32, __be32; typedef u64 __le64, __be64; typedef u16 __sum16;
typedef u64 dma_addr_t, phys_addr_t, resource_size_t; typedef u32 gfp_t; typedef s64 ktime_t; typedef long ssize_t;
typedef struct { u8 b[16]; } guid_t;

#define __packed __attribute__((packed))
#define __aligned(n) __attribute__((aligned(n)))
#define __printf(a, b) __attribute__((format(printf, a, b)))
#define __always_inline inline __attribute__((always_inline))
#define __maybe_unused __attribute__((unused))
#define __must_check
#define __iomem
#define __rcu
#define __user
#define __force
#define __init
#define __exit
#define __counted_by(x)
#define fallthrough __attribute__((fallthrough))
#define likely(x) __builtin_expect(!!(x), 1)
#define unlikely(x) __builtin_expect(!!(x), 0)
#define barrier() __asm__ volatile("" ::: "memory")
#define READ_ONCE(x) (*(const volatile typeof(x) *)&(x))
#define WRITE_ONCE(x, v) (*(volatile typeof(x) *)&(x) = (v))
#define smp_mb() __sync_synchronize()
#define mb() __sync_synchronize()
#define wmb() __sync_synchronize()
#define rmb() __sync_synchronize()
#define dma_wmb() barrier()
#define dma_rmb() barrier()

#define EPERM 1
#define ENOENT 2
#define ESRCH 3
#define EIO 5
#define E2BIG 7
#define EAGAIN 11
#define ENOMEM 12
#define EFAULT 14
#define EBUSY 16
#define EEXIST 17
#define ENODEV 19
#define EINVAL 22
#define ENOSPC 28
#define EPIPE 32
#define ENODATA 61
#define EOPNOTSUPP 95
#define ENOTCONN 107
#define ETIMEDOUT 110
#define EALREADY 114
#define EINPROGRESS 115
#define ECANCELED 125
#define ENOTSUPP 524
#define ENOLINK 67
#define IS_ERR_VALUE(x) unlikely((unsigned long)(void *)(x) >= (unsigned long)-4095)
#define IS_ERR(p) IS_ERR_VALUE(p)
#define PTR_ERR(p) ((long)(p))
#define ERR_PTR(e) ((void *)(long)(e))
#define IS_ERR_OR_NULL(p) (!(p) || IS_ERR(p))

/* Configuration switches used by the drivers. */
#define IS_ENABLED(x) 0
#define THIS_MODULE NULL
#define KBUILD_MODNAME "wlan"

/* ---- numbers ---- */
#define BITS_PER_LONG 64
#define BITS_PER_BYTE 8
#define BIT(n) (1UL << (n))
#define BIT_ULL(n) (1ULL << (n))
#define GENMASK(h, l) ((~0UL << (l)) & (~0UL >> (63 - (h))))
#define GENMASK_ULL(h, l) GENMASK(h, l)
#define BITS_TO_LONGS(n) (((n) + 63) / 64)
#define BITS_TO_BYTES(n) (((n) + 7) / 8)
#define DECLARE_BITMAP(name, bits) unsigned long name[BITS_TO_LONGS(bits)]
#define U8_MAX 0xff
#define S8_MAX 127
#define S8_MIN (-128)
#define U16_MAX 0xffff
#define S16_MAX 32767
#define S16_MIN (-32768)
#define U32_MAX 0xffffffffU
#define S32_MAX 0x7fffffff
#define U64_MAX (~0ULL)
#define UINT_MAX 0xffffffffU
#define ULONG_MAX (~0UL)
#define KHZ_PER_MHZ 1000
#define HZ_PER_MHZ 1000000UL
#define USEC_PER_MSEC 1000L
#define USEC_PER_SEC 1000000L
#define NSEC_PER_USEC 1000L
#define NSEC_PER_MSEC 1000000L
#define SZ_1K 1024
#define SZ_2K 2048
#define SZ_4K 4096
#define SZ_16K 16384
#define PAGE_SIZE 4096

#define BUILD_BUG_ON_ZERO(e) ((int)sizeof(struct { int : -!!(e); }))
extern void lx_build_bug(void) __attribute__((error("violated build condition")));
#define BUILD_BUG_ON(c) do { if (__builtin_constant_p(c) && (c)) lx_build_bug(); } while (0)
#define BUILD_BUG_ON_MSG(c, m) BUILD_BUG_ON(c)
#define static_assert(c, ...) _Static_assert(c, "" __VA_ARGS__)
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#define container_of(p, t, m) ((t *)((char *)(p) - offsetof(t, m)))
#define sizeof_field(t, m) sizeof(((t *)0)->m)
#define offsetofend(t, m) (offsetof(t, m) + sizeof_field(t, m))
#define struct_size(p, m, n) (sizeof(*(p)) + sizeof(*(p)->m) * (n))
#define struct_size_t(t, m, n) struct_size((t *)0, m, n)
#define flex_array_size(p, m, n) (sizeof(*(p)->m) * (n))
#define __struct_group(TAG, NAME, ATTRS, ...) union { struct { __VA_ARGS__ } ATTRS; struct TAG { __VA_ARGS__ } ATTRS NAME; } ATTRS
#define struct_group(NAME, ...) __struct_group(, NAME, , __VA_ARGS__)
#define struct_group_tagged(TAG, NAME, ...) __struct_group(TAG, NAME, , __VA_ARGS__)
#define DECLARE_FLEX_ARRAY(T, n) struct { struct { } __e_##n; T n[]; }
#define __stringify_1(x...) #x
#define __stringify(x...) __stringify_1(x)
#define typecheck(t, x) 1
#define __must_be_array(a) 0

#define min(a, b) ({ typeof(a) _a = (a); typeof(b) _b = (b); _a < _b ? _a : _b; })
#define max(a, b) ({ typeof(a) _a = (a); typeof(b) _b = (b); _a > _b ? _a : _b; })
#define min_t(t, a, b) ({ t _a = (a); t _b = (b); _a < _b ? _a : _b; })
#define max_t(t, a, b) ({ t _a = (a); t _b = (b); _a > _b ? _a : _b; })
#define min3(a, b, c) min(min(a, b), c)
#define max3(a, b, c) max(max(a, b), c)
#define clamp_t(t, v, lo, hi) min_t(t, max_t(t, v, lo), hi)
#define clamp(v, lo, hi) clamp_t(typeof(v), v, lo, hi)
#define clamp_val(v, lo, hi) clamp(v, lo, hi)
#define swap(a, b) do { typeof(a) _t = (a); (a) = (b); (b) = _t; } while (0)
#define abs(x) ({ typeof(x) _x = (x); _x < 0 ? -_x : _x; })
#define abs_diff(a, b) ({ typeof(a) _a = (a); typeof(b) _b = (b); _a > _b ? _a - _b : _b - _a; })
#define DIV_ROUND_UP(n, d) (((n) + (d) - 1) / (d))
#define DIV_ROUND_DOWN_ULL(n, d) ((u64)(n) / (d))
#define DIV_ROUND_UP_ULL(n, d) (((u64)(n) + (d) - 1) / (d))
#define DIV_ROUND_CLOSEST(x, d) ({ typeof(x) _x = (x); typeof(d) _d = (d); ((typeof(x))-1 > 0 || (_x > 0) == (_d > 0)) ? (_x + _d / 2) / _d : (_x - _d / 2) / _d; })
static inline u64 DIV_ROUND_CLOSEST_ULL(u64 value, u64 divisor) {
    return value / divisor + (value % divisor >= divisor - divisor / 2);
}
#define ALIGN(x, a) (((x) + (typeof(x))(a) - 1) & ~((typeof(x))(a) - 1))
#define ALIGN_DOWN(x, a) ((x) & ~((typeof(x))(a) - 1))
#define IS_ALIGNED(x, a) (((x) & ((typeof(x))(a) - 1)) == 0)
#define PTR_ALIGN(p, a) ((typeof(p))ALIGN((unsigned long)(p), (a)))
#define round_up(x, y) ALIGN(x, y)
#define round_down(x, y) ALIGN_DOWN(x, y)
#define roundup(x, y) (DIV_ROUND_UP(x, y) * (y))
#define do_div(n, base) ({ u32 _r = (n) % (base); (n) /= (base); _r; })
static inline u64 div_u64(u64 a, u32 b) { return a / b; }
static inline u64 div_u64_rem(u64 a, u32 b, u32 *r) { *r = a % b; return a / b; }
static inline s64 div_s64(s64 a, s32 b) { return a / b; }
static inline u64 div64_u64(u64 a, u64 b) { return a / b; }
#define upper_32_bits(x) ((u32)((u64)(x) >> 32))
#define lower_32_bits(x) ((u32)(x))
static inline s32 sign_extend32(u32 v, int bit) { int s = 31 - bit; return (s32)(v << s) >> s; }
static inline s64 sign_extend64(u64 v, int bit) { int s = 63 - bit; return (s64)(v << s) >> s; }
static inline unsigned long __ffs(unsigned long v) { return __builtin_ctzl(v); }
static inline unsigned long __fls(unsigned long v) { return 63 - __builtin_clzl(v); }
#define __bf_shf(m) (__builtin_ffsll(m) - 1)
#define ffs(x) __builtin_ffs(x)
static inline int fls(unsigned v) { return v ? 32 - __builtin_clz(v) : 0; }
static inline int fls64(u64 v) { return v ? 64 - __builtin_clzll(v) : 0; }
#define ilog2(x) (63 - __builtin_clzll((u64)(x)))
#define order_base_2(x) ((x) > 1 ? ilog2((x) - 1) + 1 : 0)
#define is_power_of_2(x) ((x) && !((x) & ((x) - 1)))
#define hweight8(x) __builtin_popcount((u8)(x))
#define hweight16(x) __builtin_popcount((u16)(x))
#define hweight32(x) __builtin_popcount(x)
#define hweight64(x) __builtin_popcountll(x)

/* ---- byte order, x86-64 and AArch64 run little endian ---- */
#define cpu_to_le16(x) ((__le16)(x))
#define cpu_to_le32(x) ((__le32)(x))
#define cpu_to_le64(x) ((__le64)(x))
#define __le16_to_cpu(x) le16_to_cpu(x)
#define le16_to_cpu(x) ((u16)(x))
#define le32_to_cpu(x) ((u32)(x))
#define le64_to_cpu(x) ((u64)(x))
#define le16_to_cpup(p) (*(const __le16 *)(p))
#define le32_to_cpup(p) (*(const __le32 *)(p))
#define cpu_to_be16(x) ((__be16)__builtin_bswap16(x))
#define cpu_to_be32(x) ((__be32)__builtin_bswap32(x))
#define be16_to_cpu(x) __builtin_bswap16(x)
#define be32_to_cpu(x) __builtin_bswap32(x)
#define htons(x) cpu_to_be16(x)
#define ntohs(x) be16_to_cpu(x)
#define le16_add_cpu(p, v) (*(p) += (v))
#define le32_add_cpu(p, v) (*(p) += (v))
#define __DEF_UNALIGNED(name, type) \
	static inline type get_unaligned_##name(const void *p) { type v; __builtin_memcpy(&v, p, sizeof(v)); return v; } \
	static inline void put_unaligned_##name(type v, void *p) { __builtin_memcpy(p, &v, sizeof(v)); }
__DEF_UNALIGNED(le16, u16)
__DEF_UNALIGNED(le32, u32)
__DEF_UNALIGNED(le64, u64)
static inline u16 get_unaligned_be16(const void *p) { return __builtin_bswap16(get_unaligned_le16(p)); }
static inline u32 get_unaligned_be32(const void *p) { return __builtin_bswap32(get_unaligned_le32(p)); }

/* ---- bit fields ---- */
#define FIELD_PREP(m, v) (((typeof(m))(v) << __bf_shf(m)) & (m))
#define FIELD_GET(m, r) ((typeof(m))(((r) & (m)) >> __bf_shf(m)))
#define FIELD_MAX(m) ((typeof(m))((m) >> __bf_shf(m)))
#define FIELD_FIT(m, v) (!((((typeof(m))(v)) << __bf_shf(m)) & ~(m)))
#define __DEF_BITS(name, stored, value) \
	static __always_inline stored name##_encode_bits(value v, value m) { return (stored)(((u64)v << __bf_shf(m)) & m); } \
	static __always_inline value name##_get_bits(stored r, value m) { return (value)(((u64)r & m) >> __bf_shf(m)); } \
	static __always_inline stored name##_replace_bits(stored r, value v, value m) { return (stored)((r & ~m) | name##_encode_bits(v, m)); } \
	static __always_inline void name##p_replace_bits(stored *p, value v, value m) { *p = name##_replace_bits(*p, v, m); }
__DEF_BITS(u8, u8, u8)
__DEF_BITS(u16, u16, u16)
__DEF_BITS(u32, u32, u32)
__DEF_BITS(u64, u64, u64)
__DEF_BITS(le16, __le16, u16)
__DEF_BITS(le32, __le32, u32)
__DEF_BITS(le64, __le64, u64)

/* ---- memory and strings, provided by the host ---- */
void *memcpy(void *, const void *, size_t);
void *memmove(void *, const void *, size_t);
void *memset(void *, int, size_t);
int memcmp(const void *, const void *, size_t);
size_t strlen(const char *);
int strcmp(const char *, const char *);
int strncmp(const char *, const char *, size_t);
static inline void *memchr_inv(const void *p, int c, size_t n) { const u8 *b = p; for (; n; n--, b++) if (*b != (u8)c) return (void *)b; return NULL; }
void *lx_alloc(size_t);
void lx_free(const void *);
int lx_vsnprintf(char *, size_t, const char *, va_list);
int lx_snprintf(char *, size_t, const char *, ...) __printf(3, 4);
void lx_log(int level, const char *, ...) __printf(2, 3);
#define GFP_KERNEL 0
#define GFP_ATOMIC 0
#define __GFP_ZERO 0
#define __GFP_NOWARN 0
/* Every allocation is cleared. */
#define kmalloc(n, g) lx_alloc(n)
#define kzalloc(n, g) lx_alloc(n)
#define kcalloc(n, s, g) lx_alloc((size_t)(n) * (s))
#define kmalloc_array(n, s, g) kcalloc(n, s, g)
#define vzalloc(n) lx_alloc(n)
#define vmalloc(n) lx_alloc(n)
#define kvzalloc(n, g) lx_alloc(n)
#define devm_kzalloc(d, n, g) lx_alloc(n)
#define devm_kcalloc(d, n, s, g) kcalloc(n, s, g)
#define kfree(p) lx_free(p)
#define kvfree(p) lx_free(p)
#define vfree(p) lx_free(p)
#define kfree_rcu(p, m) lx_free(p)
#define kfree_sensitive(p) lx_free(p)
static inline void *kmemdup(const void *p, size_t n, gfp_t g) { void *d = lx_alloc(n); if (d) memcpy(d, p, n); return d; }
#define snprintf lx_snprintf
#define scnprintf lx_snprintf
#define memset_after(o, v, m) memset((u8 *)(o) + offsetofend(typeof(*(o)), m), v, sizeof(*(o)) - offsetofend(typeof(*(o)), m))

/* ---- messages ---- */
struct device { void *driver_data; struct pci_dev *pdev; };
#define KERN_ERR ""
#define KERN_WARNING ""
#define KERN_INFO ""
#define KERN_DEBUG ""
#define dev_err(d, ...) ((void)(d), lx_log(0, __VA_ARGS__))
#define dev_warn(d, ...) ((void)(d), lx_log(1, __VA_ARGS__))
#define dev_info(d, ...) ((void)(d), lx_log(2, __VA_ARGS__))
#define dev_notice(d, ...) ((void)(d), lx_log(2, __VA_ARGS__))
#define dev_dbg(d, ...) ((void)(d), lx_log(3, __VA_ARGS__))
#define printk(...) lx_log(2, __VA_ARGS__)
#define pr_err(...) lx_log(0, __VA_ARGS__)
#define net_ratelimit() 1
#define WARN(c, ...) ({ bool _w = !!(c); if (_w) lx_log(1, __VA_ARGS__); _w; })
#define WARN_ONCE(c, ...) ({ static bool _once; bool _w = !!(c); if (_w && !_once) { _once = true; lx_log(1, __VA_ARGS__); } _w; })
#define WARN_ON(c) WARN(c, "warning at %s:%d\n", __func__, __LINE__)
#define WARN_ON_ONCE(c) WARN_ONCE(c, "warning at %s:%d\n", __func__, __LINE__)
#define print_hex_dump_bytes(p, t, b, n) ((void)(b), (void)(n))
#define print_hex_dump(l, p, t, w, g, b, n, a) ((void)(b), (void)(n))
#define str_enable_disable(v) ((v) ? "enable" : "disable")
static inline void *dev_get_drvdata(const struct device *d) { return d->driver_data; }
static inline void dev_set_drvdata(struct device *d, void *p) { d->driver_data = p; }
#define dev_name(d) "wlan"
#define dev_coredumpv(d, p, n, g) lx_free(p)

/* Diagnostic dumps have no reader. */
struct seq_file { int unused; };
#define seq_printf(m, ...) ((void)(m))
#define seq_puts(m, s) ((void)(m), (void)(s))

/* ---- modules ---- */
typedef unsigned long kernel_ulong_t;
#define EXPORT_SYMBOL(x) extern int __exported_##x
#define EXPORT_SYMBOL_GPL(x) extern int __exported_##x
#define MODULE_AUTHOR(x) extern int __module_info
#define MODULE_DESCRIPTION(x) extern int __module_info
#define MODULE_LICENSE(x) extern int __module_info
#define MODULE_FIRMWARE(x) extern int __module_info
#define MODULE_PARM_DESC(a, b) extern int __module_info
#define MODULE_DEVICE_TABLE(a, b) extern int __module_info
#define module_param_named(a, b, c, d) extern int __module_info
#define module_param(a, b, c) extern int __module_info

/* ---- bit sets ---- */
#define __BW(p, n) ((unsigned long *)(p))[(n) / 64]
static inline void __set_bit(long n, volatile unsigned long *p) { __BW(p, n) |= 1UL << (n % 64); }
static inline void __clear_bit(long n, volatile unsigned long *p) { __BW(p, n) &= ~(1UL << (n % 64)); }
static inline bool test_bit(long n, const volatile unsigned long *p) { return __BW(p, n) >> (n % 64) & 1; }
#define set_bit __set_bit
#define clear_bit __clear_bit
static inline bool test_and_set_bit(long n, volatile unsigned long *p) { bool o = test_bit(n, p); set_bit(n, p); return o; }
static inline bool test_and_clear_bit(long n, volatile unsigned long *p) { bool o = test_bit(n, p); clear_bit(n, p); return o; }
static inline unsigned long lx_find(const unsigned long *p, unsigned long size, unsigned long from, bool want)
{
	for (; from < size; from++)
		if (test_bit(from, p) == want)
			return from;
	return size;
}
#define find_first_bit(p, s) lx_find(p, s, 0, true)
#define find_next_bit(p, s, f) lx_find(p, s, f, true)
#define find_first_zero_bit(p, s) lx_find(p, s, 0, false)
#define find_next_zero_bit(p, s, f) lx_find(p, s, f, false)
#define for_each_set_bit(b, p, s) for ((b) = find_first_bit(p, s); (b) < (s); (b) = find_next_bit(p, s, (b) + 1))
#define for_each_clear_bit(b, p, s) for ((b) = find_first_zero_bit(p, s); (b) < (s); (b) = find_next_zero_bit(p, s, (b) + 1))
#define bitmap_zero(p, n) memset(p, 0, BITS_TO_LONGS(n) * 8)
#define bitmap_copy(d, s, n) memcpy(d, s, BITS_TO_LONGS(n) * 8)
#define bitmap_empty(p, n) (find_first_bit(p, n) >= (n))
#define bitmap_weight(p, n) ({ unsigned _i, _c = 0; for_each_set_bit(_i, p, n) _c++; _c; })
static inline void bitmap_fill(unsigned long *p, unsigned n) { memset(p, 0, BITS_TO_LONGS(n) * 8); while (n--) set_bit(n, p); }
static inline void bitmap_or(unsigned long *d, const unsigned long *a, const unsigned long *b, unsigned n) { for (unsigned i = 0; i < BITS_TO_LONGS(n); i++) d[i] = a[i] | b[i]; }

/* ---- lists ---- */
struct list_head { struct list_head *next, *prev; };
#define LIST_HEAD_INIT(n) { &(n), &(n) }
#define LIST_HEAD(n) struct list_head n = LIST_HEAD_INIT(n)
static inline void INIT_LIST_HEAD(struct list_head *l) { l->next = l->prev = l; }
static inline void lx_link(struct list_head *n, struct list_head *p, struct list_head *x) { x->prev = n; n->next = x; n->prev = p; p->next = n; }
static inline void list_add(struct list_head *n, struct list_head *h) { lx_link(n, h, h->next); }
static inline void list_add_tail(struct list_head *n, struct list_head *h) { lx_link(n, h->prev, h); }
static inline void list_del_init(struct list_head *e) { e->next->prev = e->prev; e->prev->next = e->next; INIT_LIST_HEAD(e); }
#define list_del list_del_init
static inline bool list_empty(const struct list_head *h) { return h->next == h; }
static inline void list_move_tail(struct list_head *e, struct list_head *h) { list_del(e); list_add_tail(e, h); }
static inline void list_splice_tail_init(struct list_head *l, struct list_head *h) { while (!list_empty(l)) list_move_tail(l->next, h); }
#define list_splice_init(l, h) list_splice_tail_init(l, h)
#define list_entry(p, t, m) container_of(p, t, m)
#define list_first_entry(h, t, m) list_entry((h)->next, t, m)
#define list_last_entry(h, t, m) list_entry((h)->prev, t, m)
#define list_first_entry_or_null(h, t, m) (list_empty(h) ? NULL : list_first_entry(h, t, m))
#define list_next_entry(p, m) list_entry((p)->m.next, typeof(*(p)), m)
#define list_for_each_entry(p, h, m) for (p = list_first_entry(h, typeof(*p), m); &p->m != (h); p = list_next_entry(p, m))
#define list_for_each_entry_safe(p, n, h, m) for (p = list_first_entry(h, typeof(*p), m), n = list_next_entry(p, m); &p->m != (h); p = n, n = list_next_entry(n, m))
#define list_for_each_entry_rcu(p, h, m, ...) list_for_each_entry(p, h, m)

/* ---- time ---- */
u64 lx_now_us(void);
void lx_wait_us(u64 us);   /* short, never polls the device */
void lx_sleep_us(u64 us);  /* polls the device while waiting */
#define HZ 1000
#define jiffies ((unsigned long)(lx_now_us() / 1000))
#define msecs_to_jiffies(m) ((unsigned long)(m))
#define usecs_to_jiffies(u) ((unsigned long)DIV_ROUND_UP(u, 1000))
#define jiffies_to_msecs(j) ((unsigned)(j))
#define round_jiffies_relative(j) (j)
#define time_after(a, b) ((long)((b) - (a)) < 0)
#define time_before(a, b) time_after(b, a)
#define time_after_eq(a, b) ((long)((a) - (b)) >= 0)
#define time_is_before_jiffies(a) time_after(jiffies, a)
#define udelay(u) lx_wait_us(u)
#define mdelay(m) lx_wait_us((u64)(m) * 1000)
#define usleep_range(a, b) lx_sleep_us(a)
#define fsleep(u) lx_sleep_us(u)
#define msleep(m) lx_sleep_us((u64)(m) * 1000)
#define cond_resched() do { } while (0)
#define ktime_get() ((ktime_t)(lx_now_us() * 1000))
#define ktime_get_ns() ((u64)ktime_get())
#define ktime_get_boottime_ns() (lx_now_us() * 1000)
#define ktime_ms_delta(a, b) (((a) - (b)) / 1000000)
#define ktime_to_us(a) ((a) / 1000)
#define read_poll_timeout(op, val, cond, sleep, timeout, before, args...) ({ \
	u64 _end = lx_now_us() + (timeout); bool _ok; \
	if ((before) && (sleep)) lx_wait_us(sleep); \
	for (;;) { \
		bool _late = lx_now_us() > _end; \
		(val) = op(args); _ok = (cond); \
		if (_ok || _late) break; \
		if (sleep) lx_wait_us(min_t(u64, sleep, 1000)); \
	} _ok ? 0 : -ETIMEDOUT; })
#define read_poll_timeout_atomic read_poll_timeout
#define readl_poll_timeout(a, v, c, s, t) read_poll_timeout(readl, v, c, s, t, false, a)

/* ---- locks: one thread owns everything ---- */
typedef struct { int unused; } spinlock_t;
struct mutex { int unused; };
#define spin_lock_init(l) ((void)(l))
#define __LX_LOCK(l) ((void)(l))
#define spin_lock __LX_LOCK
#define spin_unlock __LX_LOCK
#define spin_lock_bh __LX_LOCK
#define spin_unlock_bh __LX_LOCK
#define spin_lock_irq __LX_LOCK
#define spin_unlock_irq __LX_LOCK
#define spin_lock_irqsave(l, f) ((void)(l), (f) = 0)
#define spin_unlock_irqrestore(l, f) ((void)(l), (void)(f))
#define mutex_init __LX_LOCK
#define mutex_destroy __LX_LOCK
#define mutex_lock __LX_LOCK
#define mutex_unlock __LX_LOCK
#define lockdep_assert_held(l) __LX_LOCK(l)
#define lockdep_assert_wiphy(l) __LX_LOCK(l)
#define local_bh_disable() do { } while (0)
#define local_bh_enable() do { } while (0)
#define rcu_read_lock() do { } while (0)
#define rcu_read_unlock() do { } while (0)
#define synchronize_rcu() do { } while (0)
#define rcu_dereference(p) (p)
#define rcu_dereference_protected(p, c) (p)
#define rcu_access_pointer(p) (p)
#define rcu_assign_pointer(p, v) ((p) = (v))
#define RCU_INIT_POINTER(p, v) ((p) = (v))
struct rcu_head { int unused; };
typedef struct { int v; } atomic_t;
typedef struct { s64 v; } atomic64_t;
#define atomic_set(a, x) ((a)->v = (x))
#define atomic_read(a) ((a)->v)
#define atomic_inc(a) ((a)->v++)
#define atomic_dec(a) ((a)->v--)
#define atomic_inc_return(a) (++(a)->v)
#define atomic_dec_if_positive(a) ({ int _n = (a)->v - 1; if (_n >= 0) (a)->v = _n; _n; })
#define atomic64_inc_return(a) (++(a)->v)
#define atomic64_set(a, x) ((a)->v = (x))
#define atomic64_read(a) ((a)->v)
#define atomic_cmpxchg(a, o, n) ({ int _p = (a)->v; if (_p == (o)) (a)->v = (n); _p; })

/* ---- deferred work ---- */
struct work_struct { struct list_head entry; void (*func)(struct work_struct *); u64 due; bool queued; };
struct delayed_work { struct work_struct work; };
struct workqueue_struct { int unused; };
extern struct workqueue_struct *system_wq;
void lx_work_init(struct work_struct *, void (*)(struct work_struct *));
bool lx_work_queue(struct work_struct *, u64 delay_us, bool move);
bool lx_work_cancel(struct work_struct *);
void lx_work_flush(struct work_struct *);
#define INIT_WORK(w, f) lx_work_init(w, f)
#define INIT_DELAYED_WORK(w, f) lx_work_init(&(w)->work, f)
#define to_delayed_work(w) container_of(w, struct delayed_work, work)
#define queue_work(q, w) ((void)(q), lx_work_queue(w, 0, false))
#define schedule_work(w) lx_work_queue(w, 0, false)
#define queue_delayed_work(q, w, d) ((void)(q), lx_work_queue(&(w)->work, (u64)(d) * 1000, false))
#define schedule_delayed_work(w, d) lx_work_queue(&(w)->work, (u64)(d) * 1000, false)
#define mod_delayed_work(q, w, d) ((void)(q), lx_work_queue(&(w)->work, (u64)(d) * 1000, true))
#define cancel_work_sync(w) lx_work_cancel(w)
#define cancel_work(w) lx_work_cancel(w)
#define cancel_delayed_work_sync(w) lx_work_cancel(&(w)->work)
#define cancel_delayed_work(w) lx_work_cancel(&(w)->work)
#define flush_work(w) lx_work_flush(w)
#define flush_delayed_work(w) lx_work_flush(&(w)->work)
#define delayed_work_pending(w) ((w)->work.queued)
#define work_pending(w) ((w)->queued)
#define alloc_workqueue(n, f, m, ...) ((struct workqueue_struct *)lx_alloc(sizeof(struct workqueue_struct)))
#define destroy_workqueue(q) lx_free(q)
#define WQ_UNBOUND 0
#define WQ_HIGHPRI 0
struct completion { unsigned done; };
#define init_completion(c) ((c)->done = 0)
#define reinit_completion(c) ((c)->done = 0)
#define complete(c) ((c)->done++)
#define complete_all(c) ((c)->done = UINT_MAX / 2)
unsigned long lx_wait_until(struct completion *, u64 end_us);
unsigned long lx_wait_done(struct completion *, unsigned long ms);
#define wait_for_completion_timeout(c, t) lx_wait_done(c, t)
#define wait_for_completion(c) lx_wait_done(c, 60000)

/* ---- averages ---- */
#define DECLARE_EWMA(name, prec, rcp) \
	struct ewma_##name { unsigned long internal; }; \
	static inline void ewma_##name##_init(struct ewma_##name *e) { e->internal = 0; } \
	static inline unsigned long ewma_##name##_read(struct ewma_##name *e) { return e->internal >> (prec); } \
	static inline void ewma_##name##_add(struct ewma_##name *e, unsigned long v) \
	{ unsigned long o = e->internal; e->internal = o ? (o * ((rcp) - 1) + (v << (prec))) / (rcp) : v << (prec); }

u32 lx_random(void);
#define get_random_u32() lx_random()
static inline void get_random_bytes(void *p, size_t n) { u8 *b = p; while (n--) *b++ = lx_random(); }

/* ---- register access ---- */
static inline u8 readb(const volatile void *a) { return *(const volatile u8 *)a; }
static inline u16 readw(const volatile void *a) { return *(const volatile u16 *)a; }
static inline u32 readl(const volatile void *a) { return *(const volatile u32 *)a; }
static inline void writeb(u8 v, volatile void *a) { *(volatile u8 *)a = v; }
static inline void writew(u16 v, volatile void *a) { *(volatile u16 *)a = v; }
static inline void writel(u32 v, volatile void *a) { *(volatile u32 *)a = v; }
