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
    int software = argc == 2 && !strcmp(argv[1], "--software");
    int webgl = argc == 2 && !strcmp(argv[1], "--webgl");
    int version = argc == 2 && !strcmp(argv[1], "--version");
    if (argc != 1 && !software && !version && !webgl) return 4;
    // Leave room for the native title bar and dock on a 1024 x 768 guest.
    char *args[11] = {"/opt/google/chrome/chrome", profile, "--no-first-run",
                      "--no-default-browser-check", "--disable-background-networking",
                      "--enable-logging=stderr", "--ozone-platform=x11",
                      "--window-size=940,560"};
    int next = 8;
    if (software) {
        puts("Requesting Chrome software rendering");
        fflush(stdout);
        args[next++] = "--disable-gpu";
    }
    if (webgl) {
        puts("Requesting Chrome WebGL probe");
        fflush(stdout);
    }
    args[next++] = version ? "--version" : webgl ? "file:///opt/webgl.html" : "file:///opt/blank.html";
    args[next] = NULL;
    execv(args[0], args);
    perror("exec Chrome");
    return 1;
}
