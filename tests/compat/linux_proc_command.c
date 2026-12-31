// What a process sees of another one: all its arguments and its owner.
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define CHECK(x) do { if (!(x)) { printf("linux_proc_command: FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)

int main(int argc, char **argv) {
    if (argc > 1) {
        // Tells the parent that the new program runs.
        write(1, "x", 1);
        pause();
        return 0;
    }
    int ready[2];
    CHECK(!pipe(ready));
    int user = getuid() ? getuid() : 1000;
    pid_t child = fork();
    CHECK(child >= 0);
    if (!child) {
        dup2(ready[1], 1);
        if (!getuid() && (setgid(user) || setuid(user))) _exit(1);
        execl("/proc/self/exe", "two words", "", "--last=ü", "end", NULL);
        _exit(1);
    }
    close(ready[1]);
    char byte, path[64], line[256];
    CHECK(read(ready[0], &byte, 1) == 1);

    static const char expected[] = "two words\0\0--last=ü\0end";
    snprintf(path, sizeof path, "/proc/%d/cmdline", child);
    int fd = open(path, O_RDONLY);
    CHECK(fd >= 0);
    CHECK(read(fd, line, sizeof line) == sizeof expected && !memcmp(line, expected, sizeof expected));
    close(fd);

    struct stat st;
    CHECK(!stat(path, &st) && (int)st.st_uid == user);
    snprintf(path, sizeof path, "/proc/%d", child);
    CHECK(!stat(path, &st) && (int)st.st_uid == user);
    CHECK(!stat("/proc/self", &st) && st.st_uid == getuid());

    // /proc is a file system of its own, and a thread is not the process.
    struct stat root, thread;
    CHECK(!stat("/", &root) && !stat("/proc", &st) && root.st_dev != st.st_dev);
    CHECK(!stat("/proc/self", &st));
    snprintf(path, sizeof path, "/proc/self/task/%d", getpid());
    CHECK(!stat(path, &thread) && thread.st_dev == st.st_dev && thread.st_ino != st.st_ino);
    CHECK(!access(path, R_OK) && !chdir(path) && access("task", F_OK) && !access("status", F_OK));

    // Such a directory can be the current one, also through a descriptor.
    char cwd[64];
    snprintf(path, sizeof path, "/proc/%d", getpid());
    CHECK(!chdir("/proc/self") && getcwd(cwd, sizeof cwd) && !strcmp(cwd, path));
    // Without room for the null byte the beginning would name another folder.
    CHECK(syscall(SYS_getcwd, cwd, strlen(path)) == -1 && errno == ERANGE);
    CHECK(syscall(SYS_getcwd, cwd, strlen(path) + 1) == (long)strlen(path) + 1);
    CHECK(!access("status", R_OK) && !access("../self", F_OK) && chdir("status"));
    CHECK((fd = open("/proc/self/task", O_RDONLY | O_DIRECTORY)) >= 0 && !chdir("/") && !fchdir(fd) && !close(fd));
    CHECK(!access(path + sizeof "/proc", F_OK) && !chdir("/"));

    CHECK(!kill(child, SIGKILL) && waitpid(child, NULL, 0) == child);
    puts("linux_proc_command: PASS");
    return 0;
}
