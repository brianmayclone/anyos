// SPDX-License-Identifier: MIT
// PE32 checked environment reads. Exit with the first failed source line.
#include <stdint.h>
typedef uint16_t W;
typedef unsigned U;
#define I __declspec(dllimport)
#define CHECK(test) do { if (!(test)) ExitProcess(__LINE__); } while (0)
I __declspec(noreturn) void __stdcall ExitProcess(U);
I int __stdcall SetEnvironmentVariableW(const W *, const W *);
I int _wgetenv_s(U *, W *, U, const W *);
I int getenv_s(U *, char *, U, const char *);

void mainCRTStartup(void) {
    static const W name[] = L"WXE_ENV32_PROBE";
    static const char narrow[] = "WXE_ENV32_PROBE";
    U need = 0;
    W wide[] = {'!', '!', '!', '!', 0x1234};
    char bytes[] = {'!', '!', '!', '!', '?'};

    CHECK(SetEnvironmentVariableW(name, L"A\u00fc\u03a9"));
    CHECK(!_wgetenv_s(&need, 0, 0, name) && need == 4);
    need = 0;
    CHECK(_wgetenv_s(&need, wide, 3, name) == 34);
    CHECK(need == 4 && !wide[0] && wide[3] == '!' && wide[4] == 0x1234);
    need = 0;
    CHECK(!_wgetenv_s(&need, wide, 4, name) && need == 4);
    CHECK(wide[0] == 'A' && wide[1] == 0xfc && wide[2] == 0x3a9 && !wide[3] && wide[4] == 0x1234);

    CHECK(SetEnvironmentVariableW(name, L"x=y"));
    need = 0;
    CHECK(!getenv_s(&need, 0, 0, narrow) && need == 4);
    need = 0;
    CHECK(getenv_s(&need, bytes, 3, narrow) == 34);
    CHECK(need == 4 && !bytes[0] && bytes[3] == '!' && bytes[4] == '?');
    need = 0;
    CHECK(!getenv_s(&need, bytes, 4, narrow) && need == 4);
    CHECK(bytes[0] == 'x' && bytes[1] == '=' && bytes[2] == 'y' && !bytes[3] && bytes[4] == '?');

    // An empty value needs room for one terminator. A deleted entry needs none.
    CHECK(SetEnvironmentVariableW(name, L""));
    CHECK(!_wgetenv_s(&need, 0, 0, name) && need == 1);
    need = 0;
    CHECK(!_wgetenv_s(&need, wide, 1, name) && need == 1 && !wide[0] && wide[1] == 0xfc);
    need = 0;
    CHECK(!getenv_s(&need, 0, 0, narrow) && need == 1);
    need = 0;
    CHECK(!getenv_s(&need, bytes, 1, narrow) && need == 1 && !bytes[0] && bytes[1] == '=');
    CHECK(SetEnvironmentVariableW(name, 0));
    wide[0] = bytes[0] = '!';
    CHECK(!_wgetenv_s(&need, wide, 4, name) && !need && !wide[0] && wide[4] == 0x1234);
    need = 99;
    CHECK(!getenv_s(&need, bytes, 4, narrow) && !need && !bytes[0] && bytes[4] == '?');
    ExitProcess(0);
}
