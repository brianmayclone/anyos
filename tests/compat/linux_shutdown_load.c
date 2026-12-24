/* Programs that are busy when the computer is switched off.
 *   linux_shutdown_load start DIR  leaves writers, threads, pipes and sockets running
 *   linux_shutdown_load check DIR  after the next start: data that was synced is there
 */
#include <dirent.h>
#include <fcntl.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <unistd.h>

enum { BLOCK = 65536, BLOCKS = 16 };

static void fill(unsigned char *data, int block) {
    for (int i = 0; i < BLOCK; i++) data[i] = (unsigned char)(i * 7 + (i >> 8) + block * 31);
}

/* Create, write, rename and delete without end. */
static void *files(void *arg) {
    char a[64], b[80], data[8192];
    memset(data, 'x', sizeof data);
    for (unsigned n = 0;; n++) {
        snprintf(a, sizeof a, "%d.%ld.%u", getpid(), (long)arg, n % 50);
        snprintf(b, sizeof b, "%s.new", a);
        int fd = open(a, O_CREAT | O_RDWR | O_TRUNC, 0600);
        for (int i = 0; i < 20; i++) (void)!write(fd, data, sizeof data);
        if (n % 5 == 0) fsync(fd);
        close(fd);
        rename(a, b);
        if (n % 3) unlink(b);
    }
    return 0;
}

static void talk(int fd, int first) {
    char c = 1;
    if (first) (void)!write(fd, &c, 1);
    for (;;) if (read(fd, &c, 1) == 1) (void)!write(fd, &c, 1);
}

static int start(void) {
    unsigned char data[BLOCK];
    int fd = open("synced", O_CREAT | O_WRONLY | O_TRUNC, 0600);
    for (int i = 0; i < BLOCKS; i++) {
        fill(data, i);
        if (write(fd, data, BLOCK) != BLOCK) return perror("write"), 1;
    }
    if (fsync(fd) || close(fd)) return perror("fsync"), 1;
    int pair[2], pipes[2];
    if (socketpair(AF_UNIX, SOCK_STREAM, 0, pair) || pipe(pipes)) return perror("pair"), 1;
    for (int kind = 0; kind < 9; kind++) {
        if (fork()) continue;
        setsid();
        signal(SIGHUP, SIG_IGN);
        pthread_t t;
        if (kind < 3) files(0);
        if (kind == 3) { for (long i = 1; i < 4; i++) pthread_create(&t, 0, files, (void *)i); files(0); }
        if (kind == 4 || kind == 5) talk(pair[kind - 4], kind == 4);
        if (kind == 6) for (;;) __asm__ volatile("");
        if (kind == 7) for (char c;;) (void)!read(pipes[0], &c, 1);
        for (;;) pause();
    }
    puts("linux_shutdown_load: STARTED");
    return 0;
}

static int check(void) {
    unsigned char data[BLOCK], want[BLOCK];
    int fd = open("synced", O_RDONLY), entries = 0;
    for (int i = 0; i < BLOCKS; i++) {
        fill(want, i);
        if (read(fd, data, BLOCK) != BLOCK || memcmp(data, want, BLOCK))
            return printf("linux_shutdown_load: FAILED synced block %d\n", i), 1;
    }
    close(fd);
    DIR *d = opendir(".");
    for (struct dirent *e; (e = readdir(d));) {
        struct stat st;
        if (stat(e->d_name, &st)) return printf("linux_shutdown_load: FAILED stat %s\n", e->d_name), 1;
        entries++;
    }
    closedir(d);
    printf("linux_shutdown_load: PASS %d entries\n", entries);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    mkdir(argv[2], 0700);
    if (chdir(argv[2])) return perror(argv[2]), 1;
    return strcmp(argv[1], "start") ? check() : start();
}
