// Memory that says what it is for. Newer compilers call these; the kind is not used.
#include <new>
namespace std { enum class __type_descriptor_t : unsigned long long; }
using Kind = std::__type_descriptor_t;
#define OUT __attribute__((visibility("default")))
OUT void *operator new(size_t n, Kind) { return ::operator new(n); }
OUT void *operator new[](size_t n, Kind) { return ::operator new[](n); }
OUT void *operator new(size_t n, const std::nothrow_t &t, Kind) noexcept { return ::operator new(n, t); }
OUT void *operator new[](size_t n, const std::nothrow_t &t, Kind) noexcept { return ::operator new[](n, t); }
OUT void *operator new(size_t n, std::align_val_t a, Kind) { return ::operator new(n, a); }
OUT void *operator new[](size_t n, std::align_val_t a, Kind) { return ::operator new[](n, a); }
OUT void operator delete(void *p, Kind) noexcept { ::operator delete(p); }
OUT void operator delete[](void *p, Kind) noexcept { ::operator delete[](p); }
OUT void operator delete(void *p, std::align_val_t a, Kind) noexcept { ::operator delete(p, a); }
OUT void operator delete[](void *p, std::align_val_t a, Kind) noexcept { ::operator delete[](p, a); }
