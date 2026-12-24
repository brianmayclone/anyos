/* A package that is installed while a program runs replaces a file that the
 * program has open and mapped. The program keeps the old content, an open
 * afterwards finds the new one.
 *   lxe run /opt/linux_held_file /opt/held/data /tmp/held-end &
 * It ends when the second file exists.
 */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

enum { SIZE = 3 << 20 };

int main(int argc, char **argv) {
    const char *path = argc > 1 ? argv[1] : "/opt/held/data";
    char now = 0, data[4096];
    int bad = 0, fd = open(path, O_RDONLY);
    char *map = mmap(0, SIZE, PROT_READ | PROT_EXEC, MAP_PRIVATE, fd, 0);
    if (fd < 0 || map == MAP_FAILED || map[0] != 'a') {
        printf("linux_held_file: FAILED start (%s)\n", strerror(errno));
        return 1;
    }
    puts("linux_held_file: READY");
    fflush(stdout);
    for (int i = 0; i < 1200 && now != 'b'; i++) {
        int again = open(path, O_RDONLY);
        if (again >= 0) {
            if (read(again, &now, 1) != 1) now = 0;
            close(again);
        }
        usleep(100000);
    }
    if (now != 'b') bad |= 1;
    for (int i = 0; argc > 2 && access(argv[2], F_OK) && i < 1200; i++) usleep(100000);
    /* Everything but the first page is touched only now. */
    for (long i = 0; i < SIZE; i += 512) if (map[i] != 'a') bad |= 2;
    for (long at = 0; at < SIZE; at += sizeof data) {
        if (read(fd, data, sizeof data) != sizeof data) { bad |= 4; break; }
        for (unsigned i = 0; i < sizeof data; i++) if (data[i] != 'a') bad |= 8;
    }
    if (bad) printf("linux_held_file: FAILED %d\n", bad);
    else puts("linux_held_file: PASS");
    return bad;
}
