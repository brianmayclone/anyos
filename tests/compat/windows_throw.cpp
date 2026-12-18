// SPDX-License-Identifier: MIT
// Compiler-generated Win64 throw descriptors, destructors and typed catch
// funclets. Supply the descriptor vtable for this freestanding image.
struct type_info {
    void *cache;
    char name[1];
    virtual const char *raw_name() const { return name; }
};
type_info fixture_type;

extern "C" __declspec(dllimport) int __uncaught_exceptions(void);
static volatile int destroyed;
struct Cleanup {
    int value;
    ~Cleanup() { destroyed += __uncaught_exceptions() == 1 ? value : -100; }
};

extern "C" __declspec(noinline) void throw_integer(void) {
    Cleanup cleanup{23};
    throw 42;
}

static volatile int inner;
static __declspec(noinline) void rethrow_integer() {
    try {
        throw_integer();
    } catch (int value) {
        inner = value;
        throw;
    }
}

static __declspec(noinline) void rethrow_helper() {
    Cleanup cleanup{7};
    throw;
}

static __declspec(noinline) void nested_helper() {
    try {
        rethrow_helper();
    } catch (int value) {
        inner += value;
        throw;
    }
}

static __declspec(noinline) void call_helper() {
    try {
        throw_integer();
    } catch (...) {
        nested_helper();
    }
}

static __declspec(noinline) int catch_local() noexcept {
    try {
        throw_integer();
    } catch (...) {
        return destroyed == 99 && !__uncaught_exceptions();
    }
    return 0;
}

extern "C" int check_catch(void) {
    try {
        throw_integer();
        return 81;
    } catch (long) {
        return 82;
    } catch (int value) {
        if (value != 42 || destroyed != 23 || __uncaught_exceptions())
            return 83;
    }
    try {
        rethrow_integer();
        return 84;
    } catch (int value) {
        if (value != 42 || inner != value || destroyed != 46 || __uncaught_exceptions())
            return 85;
    }
    try {
        call_helper();
        return 86;
    } catch (int value) {
        if (value != 42 || inner != 84 || destroyed != 76 || __uncaught_exceptions())
            return 87;
    }
    return catch_local() ? 57 : 88;
}
