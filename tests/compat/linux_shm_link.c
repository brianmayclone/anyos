// SPDX-License-Identifier: MIT
// cc -O2 -Wall -Wextra -Werror -static linux_shm_link.c -o shm-link
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <semaphore.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { perror(#test); return 1; } } while (0)

int main(void) {
    char dir[] = "/dev/shm/lxe-link-XXXXXX";
    CHECK(mkdtemp(dir) && !chdir(dir));
    int fd = open("first", O_CREAT | O_EXCL | O_RDWR, 0600);
    CHECK(fd >= 0 && write(fd, "test", 4) == 4);
    CHECK(!link("first", "other"));
    CHECK(link("first", "other") == -1 && errno == EEXIST);
    struct stat a, b;
    struct statx sx;
    CHECK(!fstat(fd, &a) && !stat("other", &b));
    CHECK(a.st_dev == b.st_dev && a.st_ino == b.st_ino && a.st_nlink == 2 && b.st_nlink == 2);
    CHECK(!statx(AT_FDCWD, "other", 0, STATX_BASIC_STATS, &sx) && sx.stx_nlink == 2);
    CHECK(!rename("first", "other") && !unlink("first"));
    int pinned = open("other", O_PATH);
    CHECK(pinned >= 0 && !fstat(pinned, &b) && b.st_nlink == 1);
    int alias = open("other", O_RDWR);
    CHECK(alias >= 0);
    char *data = mmap(NULL, 4, PROT_READ | PROT_WRITE, MAP_SHARED, alias, 0);
    CHECK(data != MAP_FAILED && !memcmp(data, "test", 4));
    CHECK(!unlink("other"));
    CHECK(!fstat(fd, &a) && !a.st_nlink && !fstat(pinned, &b) && !b.st_nlink);
    data[2] = 'n';
    char buffer[4];
    CHECK(pread(fd, buffer, 4, 0) == 4 && !memcmp(buffer, "tent", 4));
    CHECK(!munmap(data, 4) && !close(alias) && !close(pinned) && !close(fd));
    CHECK(!chdir("/") && !rmdir(dir));

    // The glibc named semaphore path publishes one initialized mapping.
    char name[64];
    snprintf(name, sizeof(name), "/lxe-sem-%s", strrchr(dir, '-') + 1);
    sem_t *first = sem_open(name, O_CREAT | O_EXCL, 0600, 0);
    CHECK(first != SEM_FAILED);
    sem_t *second = sem_open(name, 0);
    CHECK(second != SEM_FAILED && !sem_unlink(name));
    CHECK(!sem_post(first) && !sem_trywait(second));
    CHECK(!sem_close(second) && !sem_close(first));
    puts("LXE_SHM_LINK_OK");
    return 0;
}
