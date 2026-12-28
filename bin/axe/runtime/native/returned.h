// Objects that functions of Android return.
#pragma once

// C++ returns an object with a destructor through a hidden address. Each
// processor passes that address in its own place. With a destructor of their
// own, even an empty one, the compiler treats these types the same way.

// android::sp<T>. Whoever returns it hands its reference over.
struct strong {
  void *object = nullptr;
  strong() = default;
  explicit strong(void *held) : object(held) {}
  ~strong() {}
};
