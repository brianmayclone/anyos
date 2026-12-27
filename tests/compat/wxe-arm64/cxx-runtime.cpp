// SPDX-License-Identifier: MIT
// Freestanding startup brackets the compiler's .CRT$XCU records. An
// exit callback observes the global destructor and calls the pure handler.
using Init = void (*)();
#define IMPORT extern "C" __declspec(dllimport)
IMPORT __declspec(noreturn) void ExitProcess(unsigned);
IMPORT __declspec(noreturn) void exit(int);
IMPORT int atexit(Init);
IMPORT void _initterm(Init *, Init *);
IMPORT Init _set_purecall_handler(Init);
IMPORT int _purecall();
IMPORT void *__RTtypeid(void *);
IMPORT int __std_type_info_compare(const void *, const void *);
IMPORT unsigned long long __std_type_info_hash(const void *);
namespace std {
class __declspec(dllimport) exception {
    struct Data { const char *message; bool owns; } data;
public:
    explicit exception(const char *) noexcept;
    exception(const exception &) noexcept;
    virtual ~exception() noexcept;
    virtual const char *what() const noexcept;
};
}
#pragma section(".CRT$XCA", read)
#pragma section(".CRT$XCZ", read)
__declspec(allocate(".CRT$XCA")) Init first;
__declspec(allocate(".CRT$XCZ")) Init last;
static volatile int stage;
struct Global {
    Global() { stage = 1; }
    ~Global() { stage = stage == 2 ? 3 : -1; }
};
static Global global;

struct A { virtual ~A() = default; };
struct B : A { int number = 42; };
struct C : A {};
__declspec(noinline) static void check(A *object) {
    auto b = dynamic_cast<B *>(object);
    if (!b || b->number != 42 || dynamic_cast<C *>(object)) ExitProcess(102);
    auto info = (char *)__RTtypeid(object);
    if (!info || __std_type_info_compare(info + 8, info + 8) ||
        !__std_type_info_hash(info + 8)) ExitProcess(103);
    try {
        (void)dynamic_cast<C &>(*object);
        ExitProcess(104);
    } catch (const std::exception &error) {
        if (!error.what() || !error.what()[0]) ExitProcess(105);
    }
}
static void pure() { ExitProcess(stage == 3 ? 42 : 106); }
static void finish() {
    _set_purecall_handler(pure);
    _purecall();
    ExitProcess(107);
}
extern "C" void mainCRTStartup() {
    if (atexit(finish)) ExitProcess(100);
    _initterm(&first + 1, &last);
    if (stage != 1) ExitProcess(101);
    A *object = new B;
    check(object);
    delete object;
    {
        char text[] = "WXE";
        std::exception original(text);
        std::exception copy(original);
        text[0] = 'X';
        if (copy.what()[0] != 'W' || original.what()[0] != 'W') ExitProcess(108);
    }
    stage = 2;
    exit(109); // Success requires both callbacks.
}
