/* Prints characters in a terminal, asks where the cursor is (ESC[6n) and
 * compares the columns with wcwidth() of the C library.
 *
 *   gcc -O2 tests/compat/terminal_width.c -o terminal_width && ./terminal_width
 *
 * Ends with 0 if all agree. Characters that the C library does not know or
 * that take no column are left out. */
#define _XOPEN_SOURCE 700
#include <locale.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <termios.h>
#include <unistd.h>
#include <wchar.h>

static int column(void) {
    char answer[32];
    int length = 0;
    struct pollfd input = {STDIN_FILENO, POLLIN, 0};
    while (length < 31 && poll(&input, 1, 2000) == 1 && read(STDIN_FILENO, answer + length, 1) == 1)
        if (answer[length++] == 'R')
            break;
    answer[length] = 0;
    int row, col;
    return sscanf(answer, "\033[%d;%dR", &row, &col) == 2 ? col : -1;
}

int main(void) {
    static const int ranges[][2] = {
        {0x20, 0x17f}, {0x2010, 0x2027}, {0x2030, 0x205e}, {0x20a0, 0x20bf}, {0x2100, 0x2bff},
        {0x3041, 0x3096}, {0x4e00, 0x4e40}, {0xac00, 0xac40}, {0xff01, 0xff60}, {0x1f000, 0x1faff},
    };
    struct termios before, raw;
    if (!setlocale(LC_ALL, "C.UTF-8") || tcgetattr(STDIN_FILENO, &before))
        return 2;
    raw = before;
    raw.c_lflag &= ~(tcflag_t)(ICANON | ECHO);
    tcsetattr(STDIN_FILENO, TCSANOW, &raw);
    int tested = 0, wrong = 0, silent = 0, list[24][3];
    for (unsigned r = 0; r < sizeof ranges / sizeof *ranges && !silent; r++)
        for (int c = ranges[r][0]; c <= ranges[r][1]; c++) {
            int width = wcwidth(c);
            if (width < 1)
                continue;
            printf("\r%lc\033[6n", (wint_t)c);
            fflush(stdout);
            int shown = column() - 1;
            if (shown < 0) {
                silent = 1;
                break;
            }
            tested++;
            if (shown != width) {
                if (wrong < 24)
                    list[wrong][0] = c, list[wrong][1] = shown, list[wrong][2] = width;
                wrong++;
            }
        }
    tcsetattr(STDIN_FILENO, TCSANOW, &before);
    printf("\r\033[K");
    for (int i = 0; i < wrong && i < 24; i++)
        printf("U+%04X terminal %d library %d\n", list[i][0], list[i][1], list[i][2]);
    if (silent)
        puts("the terminal does not tell the position");
    printf("%d characters, %d differ\n", tested, wrong);
    return silent || wrong;
}
