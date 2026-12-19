// SPDX-License-Identifier: MIT
// Generate MS-ABI RTTI and real __RTDynamicCast calls with clang-cl.
class type_info;
namespace std {
using ::type_info;
class exception {
    const char *message;
    bool owns;
public:
    virtual ~exception() noexcept;
    virtual const char *what() const noexcept;
};
class bad_cast : public exception {};
class bad_typeid : public exception {};
}

struct ExceptionData {
    const char *what;
    bool owns;
};
extern "C" __declspec(dllimport) void __std_exception_copy(const ExceptionData *, ExceptionData *);
extern "C" __declspec(dllimport) void __std_exception_destroy(ExceptionData *);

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

__declspec(noinline) const type_info *dynamic_type(Base *p) { return &typeid(*p); }
__declspec(noinline) int null_type() {
    try {
        dynamic_type(nullptr);
        return 117;
    } catch (const std::bad_typeid &error) {
        return error.what() && *error.what() ? 0 : 118;
    }
}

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

struct MemberDisplacement {
    int member, vbptr, vbtable;
};
extern "C" __declspec(dllimport) void *__AdjustPointer(void *, const MemberDisplacement *);

static int check_messages() {
    unsigned char object[48];
    int offsets[] = {0, 16, -8};
    int *table = offsets;
    __builtin_memcpy(object + 8, &table, sizeof table);
    MemberDisplacement direct{12, -1, 0}, forward{4, 8, 4}, backward{0, 8, 8};
    if (__AdjustPointer(object, &direct) != object + 12 ||
        __AdjustPointer(object, &forward) != object + 28 ||
        __AdjustPointer(object, &backward) != object)
        return 121;

    ExceptionData borrowed{"literal", false}, copy{};
    __std_exception_copy(&borrowed, &copy);
    if (copy.what != borrowed.what || copy.owns)
        return 111;
    __std_exception_destroy(&copy);
    if (copy.what || copy.owns || borrowed.what[0] != 'l')
        return 112;
    char text[] = "owned";
    ExceptionData from{text, true};
    __std_exception_copy(&from, &copy);
    text[0] = 'x';
    if (!copy.owns || !copy.what || copy.what == text || copy.what[0] != 'o' ||
        copy.what[4] != 'd' || copy.what[5])
        return 113;
    ExceptionData second{};
    __std_exception_copy(&copy, &second);
    if (!second.owns || !second.what || second.what == copy.what)
        return 114;
    __std_exception_destroy(&copy);
    if (copy.owns || copy.what || second.what[0] != 'o')
        return 115;
    __std_exception_destroy(&second);
    __std_exception_destroy(&second);
    __std_exception_copy(&second, &copy);
    return !second.owns && !second.what && !copy.what && !copy.owns ? 0 : 116;
}
}

extern "C" int check_rtti(void) {
    int messages = check_messages();
    if (messages)
        return messages;
    Base plain;
    Leaf leaf;
    Hidden private_base;
    Both duplicate;
    if (dynamic_type(&leaf) != &typeid(Leaf) || dynamic_type(&plain) != &typeid(Base))
        return 119;
    if (int status = null_type())
        return status;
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
