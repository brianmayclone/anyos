// SPDX-License-Identifier: MIT
// A program in the Terminal: its size, whole lines, single keys, Ctrl+D.
#include <stdio.h>
#include <string.h>
#include <sys/ioctl.h>
#include <termios.h>
#include <unistd.h>

static int step(const char *name) {
    printf("KEYS %s\n", name);
    return fflush(stdout);
}

int main(void) {
    char buf[64];
    struct winsize size = {0};
    struct termios old, raw;
    if (ioctl(0, TIOCGWINSZ, &size) || tcgetattr(0, &old)) return 1;
    printf("KEYS size %u %u\n", size.ws_col, size.ws_row);
    step("line");
    ssize_t n = read(0, buf, sizeof buf);
    if (n != 3 || memcmp(buf, "ab\n", 3)) return 2;
    raw = old;
    cfmakeraw(&raw);
    if (tcsetattr(0, TCSANOW, &raw)) return 3;
    step("enter");
    if (read(0, buf, sizeof buf) != 1 || buf[0] != '\r') return 4;
    step("raw-eof");
    if (read(0, buf, sizeof buf) != 1 || buf[0] != 4) return 5;
    if (tcsetattr(0, TCSANOW, &old)) return 6;
    step("eof");
    if (read(0, buf, sizeof buf) != 0) return 7;
    step("done");
    // Typed now, read by nobody here: the command line gets it.
    sleep(3);
    puts("linux_terminal_input: PASS");
    return 0;
}
