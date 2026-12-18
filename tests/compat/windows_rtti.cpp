// SPDX-License-Identifier: MIT
// Generate MS-ABI RTTI and real __RTDynamicCast calls with clang-cl.
namespace std {
class exception {
    const char *message;
    bool owns;
public:
    virtual ~exception() noexcept;
    virtual const char *what() const noexcept;
};
class bad_cast : public exception {};
}

namespace {
struct Base {
    virtual int read() const { return 7; }
};
struct Middle : Base {};
struct Other {
    virtual int other() const { return 11; }
};
struct Leaf : Other, Middle {
    int read() const override { return 19; }
};
struct Hidden : private Base {
    Base *expose() { return this; }
};
struct Left : Base {};
struct Right : Base {};
struct Both : Other, Left, Right {};

__declspec(noinline) Leaf *down(Base *p) { return dynamic_cast<Leaf *>(p); }
__declspec(noinline) Other *cross(Base *p) { return dynamic_cast<Other *>(p); }
__declspec(noinline) Hidden *hidden(Base *p) { return dynamic_cast<Hidden *>(p); }
__declspec(noinline) Base *ambiguous(Other *p) { return dynamic_cast<Base *>(p); }
__declspec(noinline) Left *left(Base *p) { return dynamic_cast<Left *>(p); }
__declspec(noinline) Both *both(Base *p) { return dynamic_cast<Both *>(p); }
__declspec(noinline) Leaf &reference(Base &p) { return dynamic_cast<Leaf &>(p); }

static volatile int destroyed;
struct Marker {
    int payload;
    ~Marker() { ++destroyed; }
};
__declspec(noinline) void raise_marker() { throw Marker{315}; }
__declspec(noinline) int check_reference(Base &p) {
    try {
        reference(p);
        return 106;
    } catch (const std::bad_cast &error) {
        const char *what = error.what();
        return what && *what ? 0 : 107;
    }
}
__declspec(noinline) int check_release() {
    try {
        raise_marker();
        return 108;
    } catch (const Marker &m) {
        if (m.payload != 315 || destroyed)
            return 109;
    }
    return destroyed == 1 ? 0 : 110;
}
}

extern "C" int check_rtti(void) {
    Base plain;
    Leaf leaf;
    Hidden private_base;
    Both duplicate;
    if (down(nullptr) || down(&plain) || cross(&plain))
        return 101;
    if (down(&leaf) != &leaf || cross(&leaf) != static_cast<Other *>(&leaf))
        return 102;
    if (hidden(private_base.expose()) || ambiguous(&duplicate))
        return 103;
    Base *lhs = static_cast<Left *>(&duplicate);
    Base *rhs = static_cast<Right *>(&duplicate);
    if (both(lhs) != &duplicate || both(rhs) != &duplicate ||
        left(lhs) != static_cast<Left *>(&duplicate) || left(rhs) != static_cast<Left *>(&duplicate))
        return 104;
    if (&reference(leaf) != &leaf)
        return 105;
    int error = check_reference(plain);
    return error ? error : check_release();
}
