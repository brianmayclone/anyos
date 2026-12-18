// SPDX-License-Identifier: MIT
// The PE compiler emits the MSVC exception type descriptors, unwind data
// and destructor for the failed reference form of __RTDynamicCast.
extern "C" __declspec(dllimport) void free(void *) noexcept;
void operator delete(void *p) noexcept { free(p); }

class type_info {
public:
    virtual ~type_info() noexcept = default;
};
[[clang::no_destroy, gnu::used]] static type_info descriptor_type;

namespace std {
class exception {
    // Corresponds to __std_exception_data. The static message requires
    // neither allocation nor a deep copy.
    const char *message;
    [[maybe_unused]] bool owns;
public:
    explicit exception(const char *text) noexcept : message(text), owns(false) {}
    virtual ~exception() noexcept = default;
    virtual const char *what() const noexcept { return message; }
};
class bad_typeid : public exception {
public:
    bad_typeid() noexcept : exception("Bad typeid!") {}
};
class bad_cast : public exception {
public:
    bad_cast() noexcept : exception("Bad dynamic_cast!") {}
};
}
static_assert(sizeof(std::bad_cast) == 24, "Win64 exception layout");
extern "C" __declspec(noreturn) void wxe_throw_bad_cast() { throw std::bad_cast(); }
extern "C" __declspec(noreturn) void wxe_throw_bad_typeid() { throw std::bad_typeid(); }
