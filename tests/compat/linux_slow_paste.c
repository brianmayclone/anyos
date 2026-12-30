// SPDX-License-Identifier: MIT
// Run in Terminal with about 64 KB in the clipboard, with the number of pastes
// as the argument. Paste that often after "PASTE NOW" and type x. The program
// reads late, when all of it is waiting.
#define _GNU_SOURCE
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <termios.h>
#include <unistd.h>

int main(int argc, char **argv) {
    int pastes = argc > 1 ? atoi(argv[1]) : 1;
    static char text[1 << 20];
    struct termios old, raw;
    if (tcgetattr(0, &old)) return 1;
    raw = old;
    cfmakeraw(&raw);
    tcsetattr(0, TCSANOW, &raw);
    if (write(1, "\033[?2004hPASTE NOW\r\n", 19) != 19) return 1;
    size_t have = 0;
    struct pollfd in = {.fd = 0, .events = POLLIN};
    poll(&in, 1, 30000);
    sleep(3 * pastes + 1);
    while (have < sizeof text && poll(&in, 1, 3000) == 1) {
        ssize_t n = read(0, text + have, sizeof text - have);
        if (n <= 0) break;
        have += n;
    }
    tcsetattr(0, TCSANOW, &old);
    unsigned long sum = 5381;
    for (size_t i = 0; i < have; i++) sum = sum * 33 + (unsigned char)text[i];
    int starts = 0, ends = 0;
    for (size_t i = 0; i + 6 <= have; i++) {
        starts += !memcmp(text + i, "\033[200~", 6);
        ends += !memcmp(text + i, "\033[201~", 6);
    }
    int whole = have > 13 && starts == pastes && ends == pastes && !memcmp(text + have - 7, "\033[201~x", 7);
    printf("\033[?2004lSLOW PASTE %s %zu bytes, %d starts, %d ends, sum %lx\n",
           whole ? "PASS" : "FAIL", have, starts, ends, sum);
    return !whole;
}
