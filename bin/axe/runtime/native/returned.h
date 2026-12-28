// Objects that functions of Android return.
#pragma once
#include <type_traits>

// C++ returns an object with a destructor through a hidden address. Each
// processor passes that address in its own place. With a destructor of their
// own, even an empty one, the compiler treats these types the same way.
template <class T> constexpr bool returned_by_address = !std::is_trivially_destructible_v<T>;

// android::sp<T>. Its reference belongs to whoever gets it, so the destructor
// does not give it back, and there are no copies.
struct strong {
  void *object = nullptr;
  strong() = default;
  explicit strong(void *held) : object(held) {}
  strong(const strong &) = delete;
  strong &operator=(const strong &) = delete;
  ~strong() {}
};
static_assert(returned_by_address<strong>);
