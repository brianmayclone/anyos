// Exercise both a Darwin stack argument list and an explicit va_list.
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <xlocale.h>

#define CHECK(test) do { if (!(test)) { printf("failed line %d: %s\n", __LINE__, #test); return 1; } } while (0)

static int listed(const char *format, ...) {
    va_list args;
    char *text = NULL;
    va_start(args, format);
    int count = vasprintf(&text, format, args);
    va_end(args);
    CHECK(count == 8 && !strcmp(text, "77 x 2.5"));
    free(text);
    char buf[16];
    va_start(args, format);
    count = vsnprintf_l(buf, sizeof buf, NULL, format, args);
    va_end(args);
    CHECK(count == 8 && !strcmp(buf, "77 x 2.5"));
    return 0;
}

int main(void) {
    CHECK(!listed("%d %s %.1f", 77, "x", 2.5));
    char *text = NULL;
    CHECK(asprintf_l(&text, NULL, "%d %s", 77, "x") == 4 && !strcmp(text, "77 x"));
    int value = 0;
    CHECK(sscanf_l(text, NULL, "%d", &value) == 1 && value == 77);
    free(text);
    // libc++ num_put formats in the C locale (NULL), then classifies digits.
    char buf[16];
    CHECK(snprintf_l(buf, sizeof buf, NULL, "%.*g", 6, 2.5) == 3 && !strcmp(buf, "2.5"));
    CHECK(asprintf_l(&text, NULL, "%.*g", 6, 2.5) == 3 && !strcmp(text, buf));
    CHECK(isdigit_l(text[0], NULL) && !isdigit_l(text[1], NULL));
    free(text);
    FILE *file = tmpfile();
    CHECK(file && fprintf(file, "%d ", 13) == 3 && fprintf_l(file, NULL, "%s", "test") == 4);
    rewind(file);
    char word[8];
    CHECK(fscanf(file, "%d %7s", &value, word) == 2 && value == 13 && !strcmp(word, "test"));
    fclose(file);
    int fds[2];
    CHECK(!pipe(fds) && dprintf(fds[1], "%d\n", 23) == 3);
    close(fds[1]);
    CHECK(dup2(fds[0], 0) == 0);
    close(fds[0]);
    CHECK(scanf("%d", &value) == 1 && value == 23);
    puts("MXE ARM64 formatted OK");
    return 0;
}
