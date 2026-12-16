#include <type_traits>
struct Deleted { ~Deleted() = delete; };
struct Throws { ~Throws() noexcept(false) {} };
struct Private { private: ~Private(); };
static_assert(std::is_destructible<int>::value);
static_assert(std::is_nothrow_destructible<const int>::value);
static_assert(std::is_nothrow_destructible<int[3][2]>::value);
static_assert(std::is_nothrow_destructible<Deleted&>::value);
static_assert(std::is_destructible<Throws>::value);
static_assert(!std::is_nothrow_destructible<Throws[2]>::value);
static_assert(!std::is_destructible<Deleted>::value);
static_assert(!std::is_destructible<Private>::value);
static_assert(!std::is_destructible<int[]>::value);
static_assert(!std::is_destructible<void>::value);
static_assert(!std::is_destructible<int()>::value);
