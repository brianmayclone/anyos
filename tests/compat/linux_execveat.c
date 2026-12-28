// Run a held ELF image after unlink and after the descriptor becomes CLOEXEC.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    dprintf(2, "EXECVEAT FAIL line=%d errno=%d\n", __LINE__, errno); return 1; \
} } while (0)

static int copy_image(int fd) {
    char buf[16384];
    int src = open("/proc/self/exe", O_RDONLY);
    CHECK(src >= 0);
    ssize_t n;
    while ((n = read(src, buf, sizeof(buf))) > 0) CHECK(write(fd, buf, n) == n);
    CHECK(!n && !close(src));
    return 0;
}

static int launch(int fd, const char *path) {
    pid_t pid = fork();
    CHECK(pid >= 0);
    if (!pid) {
        char number[32];
        snprintf(number, sizeof(number), "%d", fd);
        char *args[] = { "renamed", number, (char *)path, "two words", "", NULL };
        char *env[] = { "VERIFY_EXEC=ok", NULL };
        execveat(fd, path, args, env, AT_EMPTY_PATH);
        dprintf(2, "execveat failed errno=%d\n", errno);
        _exit(2);
    }
    int status;
    CHECK(waitpid(pid, &status, 0) == pid && status == 0);
    return 0;
}

int main(int argc, char **argv) {
    if (argc == 5) {
        char bytes[256];
        int cmd = open("/proc/self/cmdline", O_RDONLY);
        CHECK(cmd >= 0);
        ssize_t n = read(cmd, bytes, sizeof(bytes));
        CHECK(n > 0 && !close(cmd));
        size_t used = 0;
        for (int i = 0; i < argc; ++i) {
            size_t len = strlen(argv[i]) + 1;
            CHECK(used + len <= (size_t)n && !memcmp(bytes + used, argv[i], len));
            used += len;
        }
        CHECK(used == (size_t)n && !strcmp(argv[3], "two words") && !*argv[4]);
        CHECK(!strcmp(argv[0], "renamed") && getenv("VERIFY_EXEC"));
        CHECK(!strcmp(getenv("VERIFY_EXEC"), "ok"));
        int fd = atoi(argv[1]);
        CHECK(fcntl(fd, F_GETFD) == -1 && errno == EBADF);
        char name[256];
        snprintf(name, sizeof(name), "/dev/fd/%d%s%s", fd, *argv[2] ? "/" : "", argv[2]);
        CHECK(getauxval(AT_EXECFN) && !strcmp((char *)getauxval(AT_EXECFN), name));
        if (!*argv[2]) {
            int exe = open("/proc/self/exe", O_RDONLY);
            struct stat a, b;
            char magic[4];
            CHECK(exe >= 0 && !fstat(exe, &a) && !stat("/proc/self/exe", &b));
            CHECK(S_ISREG(a.st_mode) && a.st_size > 4 && a.st_size == b.st_size);
            CHECK(a.st_ino == b.st_ino && a.st_dev == b.st_dev);
            CHECK(read(exe, magic, 4) == 4 && !memcmp(magic, "\177ELF", 4));
            CHECK(!close(exe));
        }
        return 0;
    }
    char *args[] = { "probe", NULL };
    CHECK(execveat(-1, "", args, NULL, 0) == -1 && errno == ENOENT);
    CHECK(execveat(-1, "", args, NULL, AT_EMPTY_PATH) == -1 && errno == EBADF);
    CHECK(execveat(-1, "", args, NULL, 0x40000000) == -1 && errno == EINVAL);
    int mem = memfd_create("exec-test", MFD_CLOEXEC);
    CHECK(mem >= 0 && !copy_image(mem));
    CHECK(lseek(mem, 17, SEEK_SET) == 17 && !launch(mem, ""));
    CHECK(lseek(mem, 0, SEEK_CUR) == 17 && !close(mem));
    char name[] = "/tmp/execveat-XXXXXX";
    int out = mkstemp(name);
    CHECK(out >= 0 && !copy_image(out) && !close(out));
    int fd = open(name, O_RDONLY | O_CLOEXEC);
    CHECK(fd >= 0 && execveat(fd, "", args, NULL, AT_EMPTY_PATH) == -1 && errno == EACCES);
    CHECK(!close(fd));
    int held = open(name, O_PATH | O_CLOEXEC);
    CHECK(held >= 0);
    int flags = fcntl(held, F_GETFL);
    CHECK(flags >= 0 && (flags & O_PATH));
    CHECK(execveat(held, "", args, NULL, AT_EMPTY_PATH) == -1 && errno == EACCES);
    CHECK(!close(held) && !chmod(name, 0700));
    int dir = open("/tmp", O_DIRECTORY | O_RDONLY | O_CLOEXEC);
    CHECK(dir >= 0 && !launch(dir, name + 5) && !close(dir));
    dir = open("/tmp", O_PATH | O_DIRECTORY | O_CLOEXEC);
    CHECK(dir >= 0 && execveat(dir, "", args, NULL, AT_EMPTY_PATH) == -1 && errno == EACCES);
    CHECK(!close(dir));
    held = open(name, O_PATH | O_CLOEXEC);
    char byte;
    CHECK(held >= 0 && read(held, &byte, 1) == -1 && errno == EBADF);
    CHECK(execveat(held, "", args, NULL, 0) == -1 && errno == ENOENT);
    CHECK(!launch(held, ""));
    fd = open(name, O_RDONLY | O_CLOEXEC);
    CHECK(fd >= 0 && !unlink(name));
    out = open(name, O_CREAT | O_EXCL | O_WRONLY, 0600);
    CHECK(out >= 0 && !close(out));
    CHECK(!launch(fd, "") && !close(fd));
    // The O_PATH descriptor alone must still select the original ELF.
    CHECK(!launch(held, "") && !close(held) && !unlink(name));
    puts("LXE_EXECVEAT_OK");
    return 0;
}
