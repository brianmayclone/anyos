// What a process sees of another one: all its arguments and its owner.
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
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

    CHECK(!kill(child, SIGKILL) && waitpid(child, NULL, 0) == child);
    puts("linux_proc_command: PASS");
    return 0;
}
