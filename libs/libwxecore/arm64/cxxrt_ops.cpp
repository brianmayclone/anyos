// SPDX-License-Identifier: MIT
// Let Clang emit ARM64 MSVC RTTI, catchable types, deleting destructors and
// unwind records. No host standard library or platform SDK is linked.
using Size = decltype(sizeof(0));
extern "C" __declspec(dllimport) void *malloc(Size) noexcept;
extern "C" __declspec(dllimport) void free(void *) noexcept;
extern "C" void __std_exception_copy(const void *, void *);
extern "C" void __std_exception_destroy(void *);
extern "C" const char *__std_type_info_name(void *, void *);
extern "C" int __std_type_info_compare(const void *, const void *);
extern "C" Size __std_type_info_hash(const void *);
extern "C" void __std_type_info_destroy_list(void *);
extern "C" __declspec(dllimport) int atexit(void (*)());

void operator delete(void *p) noexcept { free(p); }
void operator delete[](void *p) noexcept { free(p); }
void operator delete(void *p, Size) noexcept { free(p); }
void operator delete[](void *p, Size) noexcept { free(p); }

static void *names;
static int registered;
static void release_names() { __std_type_info_destroy_list(&names); }

class type_info {
    mutable const char *cache;
    char decorated[1];
public:
    __declspec(dllexport) virtual ~type_info() noexcept;
    __declspec(dllexport) const char *raw_name() const noexcept { return decorated; }
    __declspec(dllexport) const char *name() const noexcept {
        if (!__atomic_exchange_n(&registered, 1, __ATOMIC_ACQ_REL))
            atexit(release_names);
        return __std_type_info_name(&cache, &names);
    }
    __declspec(dllexport) bool before(const type_info &other) const noexcept {
        return __std_type_info_compare(&cache, &other.cache) < 0;
    }
    __declspec(dllexport) bool operator==(const type_info &other) const noexcept {
        return __std_type_info_compare(&cache, &other.cache) == 0;
    }
    __declspec(dllexport) bool operator!=(const type_info &other) const noexcept {
        return !(*this == other);
    }
    __declspec(dllexport) Size hash_code() const noexcept { return __std_type_info_hash(&cache); }
};
type_info::~type_info() noexcept = default;

namespace std {
struct nothrow_t {};
enum class align_val_t : Size {};
class __declspec(dllexport) exception {
    struct Data { const char *message; bool owns; } data;
public:
    exception() noexcept : data{} {}
    explicit exception(const char *text) noexcept : data{} {
        const Data source{text, true};
        __std_exception_copy(&source, &data);
    }
    exception(const char *text, int) noexcept : data{text, false} {}
    exception(const exception &other) noexcept : data{} {
        __std_exception_copy(&other.data, &data);
    }
    exception &operator=(const exception &other) noexcept {
        if (this != &other) {
            __std_exception_destroy(&data);
            __std_exception_copy(&other.data, &data);
        }
        return *this;
    }
    virtual ~exception() noexcept { __std_exception_destroy(&data); }
    virtual const char *what() const noexcept {
        return data.message ? data.message : "Unknown exception";
    }
};
class bad_alloc : public exception {
public:
    bad_alloc() noexcept : exception("bad allocation", 1) {}
};
class bad_cast : public exception {
public:
    bad_cast() noexcept : exception("Bad dynamic_cast!", 1) {}
};
class bad_typeid : public exception {
public:
    bad_typeid() noexcept : exception("Bad typeid!", 1) {}
};
}
static_assert(sizeof(std::exception) == 24);
extern "C" __declspec(noreturn) void wxe_throw_bad_cast() { throw std::bad_cast(); }
extern "C" __declspec(noreturn) void wxe_throw_bad_typeid() { throw std::bad_typeid(); }

void *operator new(Size size) {
    if (void *p = malloc(size ? size : 1)) return p;
    throw std::bad_alloc();
}
void *operator new[](Size size) { return ::operator new(size); }

#define EXPORT __declspec(dllexport)
EXPORT void *operator new(Size n, const std::nothrow_t &) noexcept { return malloc(n ? n : 1); }
EXPORT void *operator new[](Size n, const std::nothrow_t &tag) noexcept { return ::operator new(n, tag); }
EXPORT void operator delete(void *p, const std::nothrow_t &) noexcept { free(p); }
EXPORT void operator delete[](void *p, const std::nothrow_t &) noexcept { free(p); }

static void *aligned(Size n, std::align_val_t align) {
    Size a = static_cast<Size>(align);
    if (!a || (a & (a - 1))) return nullptr;
    if (a < sizeof(void *)) a = sizeof(void *);
    Size extra = a - 1 + sizeof(void *);
    if (n > ~Size(0) - extra) return nullptr;
    void *base = malloc((n ? n : 1) + extra);
    if (!base) return nullptr;
    void **p = reinterpret_cast<void **>((reinterpret_cast<Size>(base) + extra) & ~(a - 1));
    p[-1] = base;
    return p;
}
static void release(void *p) { if (p) free(static_cast<void **>(p)[-1]); }
EXPORT void *operator new(Size n, std::align_val_t a) {
    if (void *p = aligned(n, a)) return p;
    throw std::bad_alloc();
}
EXPORT void *operator new[](Size n, std::align_val_t a) { return ::operator new(n, a); }
EXPORT void *operator new(Size n, std::align_val_t a, const std::nothrow_t &) noexcept { return aligned(n, a); }
EXPORT void *operator new[](Size n, std::align_val_t a, const std::nothrow_t &) noexcept { return aligned(n, a); }
EXPORT void operator delete(void *p, std::align_val_t) noexcept { release(p); }
EXPORT void operator delete[](void *p, std::align_val_t) noexcept { release(p); }
EXPORT void operator delete(void *p, Size, std::align_val_t) noexcept { release(p); }
EXPORT void operator delete[](void *p, Size, std::align_val_t) noexcept { release(p); }
EXPORT void operator delete(void *p, std::align_val_t, const std::nothrow_t &) noexcept { release(p); }
EXPORT void operator delete[](void *p, std::align_val_t, const std::nothrow_t &) noexcept { release(p); }
