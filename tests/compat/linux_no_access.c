/* System calls must not read memory that the program itself cannot read. */
#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/uio.h>
#include <unistd.h>

#define CHECK(c) do { errno = 0; if (!(c)) { \
    printf("linux_no_access: FAIL line %d: %s (%s)\n", __LINE__, #c, strerror(errno)); return 1; } } while (0)

int main(void) {
    int pipes[2], pair[2];
    char *p = mmap(NULL, 3 * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    FILE *file = tmpfile();
    CHECK(p != MAP_FAILED && file && !pipe(pipes) && !socketpair(AF_UNIX, SOCK_STREAM, 0, pair));
    memset(p, 'x', 3 * 4096);
    CHECK(mprotect(p + 4096, 4096, PROT_NONE) == 0);
    char *locked = p + 4096;
    CHECK(pwrite(fileno(file), locked, 16, 0) == -1 && errno == EFAULT);
    CHECK(write(pipes[1], locked, 16) == -1 && errno == EFAULT);
    CHECK(send(pair[0], locked, 16, 0) == -1 && errno == EFAULT);
    CHECK(access(locked, F_OK) == -1 && errno == EFAULT);
    CHECK(read(pipes[0], locked, 0) == 0);
    CHECK(write(pipes[1], p, 16) == 16 && read(pipes[0], locked, 16) == -1 && errno == EFAULT);
    /* Readable again, with the same content. */
    CHECK(mprotect(locked, 4096, PROT_READ) == 0 && locked[0] == 'x');
    CHECK(pwrite(fileno(file), locked, 4096, 0) == 4096);
    CHECK(read(pipes[0], locked, 16) == -1 && errno == EFAULT);
    /* Never touched pages are read as zeros. */
    char *fresh = mmap(NULL, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(pwrite(fileno(file), fresh, 4096, 0) == 4096);
    puts("linux_no_access: PASS");
    return 0;
}
