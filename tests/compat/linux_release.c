// SPDX-License-Identifier: MIT
// Programs choose system calls by the kernel release. uname and /proc/version
// have to name the same one, not older than that of the distribution.
#include <stdio.h>
#include <string.h>
#include <sys/utsname.h>

int main(void) {
    struct utsname u;
    char word[2][64], release[128] = "";
    int major = 0, minor = 0;
    FILE *f = fopen("/proc/version", "r");
    int ok = f && fscanf(f, "%63s %63s %127s", word[0], word[1], release) == 3;
    ok = ok && !uname(&u) && sscanf(u.release, "%d.%d", &major, &minor) == 2;
    printf("release %s, /proc/version %s\n", u.release, release);
    ok = ok && !strcmp(u.release, release) && (major > 6 || (major == 6 && minor >= 1));
    puts(ok ? "linux-release: PASS" : "linux-release: FAIL");
    return !ok;
}
