// Test-only Linux launcher. Chrome and its libraries remain unmodified.
// No user data or external websites are involved in this probe.
#define _GNU_SOURCE
#include <grp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (setgroups(0, NULL) || setgid(1000) || setuid(1000) ||
        getuid() != 1000 || geteuid() != 1000 || getgid() != 1000) {
        perror("drop privileges");
        return 2;
    }
    char home[] = "/tmp/chrome-test-XXXXXX";
    if (!mkdtemp(home) || setenv("HOME", home, 1)) {
        perror("temporary profile");
        return 3;
    }
    char profile[128];
    snprintf(profile, sizeof(profile), "--user-data-dir=%s/test", home);
    printf("Launching Chrome as uid=%d gid=%d\n", getuid(), getgid());
    fflush(stdout);
    const char *path = "/opt/google/chrome/chrome";
    const char *target = argc == 2 && !strcmp(argv[1], "--version")
        ? "--version" : "file:///opt/blank.html";
    execl(path, path, profile, "--no-first-run", "--no-default-browser-check",
          "--disable-background-networking", "--enable-logging=stderr", "--ozone-platform=x11", target, (char *)NULL);
    perror("exec Chrome");
    return 1;
}
