// SPDX-License-Identifier: MIT
// Build with cc linux_nss.c -o account. Run under lxe run, with and without
// --user, as an ordinary account whose name is the argument.
// --host uses process-local NSS settings and never changes /etc.
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <grp.h>
#include <nss.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void check_identity(const char *name_shown) {
    char buf[512];
    struct passwd entry, *pw;
    struct group group, *gr;
    assert(!getpwuid_r(getuid(), &entry, buf, sizeof(buf), &pw) && pw);
    assert(pw->pw_uid == getuid() && pw->pw_gid == getgid());
    assert(!strcmp(pw->pw_name, name_shown));
    assert(!strcmp(pw->pw_dir, getenv("HOME")));
    assert(!strcmp(pw->pw_shell, "/bin/bash"));
    assert(!getpwnam_r(name_shown, &entry, buf, sizeof(buf), &pw) && pw);
    assert(pw->pw_uid == getuid());
    const char *always = strrchr(getenv("HOME"), '/') + 1;
    assert(!getpwnam_r(always, &entry, buf, sizeof(buf), &pw) && pw);
    assert(pw->pw_uid == getuid() && !strcmp(pw->pw_name, always));
    assert(!getgrgid_r(getgid(), &group, buf + 1, sizeof(buf)-1, &gr) && gr);
    assert(gr->gr_gid == getgid() && !gr->gr_mem[0]);
    assert(!strcmp(gr->gr_name, getuid() == getgid() ? name_shown : always));
    char name[32], own[33];
    snprintf(name, sizeof(name), "lxe-%u", getgid());
    snprintf(own, sizeof(own), "%s", gr->gr_name);
    for (int i = 0; i < 2; ++i) {
        assert(!getgrnam_r(i ? own : name, &group, buf, sizeof(buf), &gr) && gr);
        assert(gr->gr_gid == getgid());
    }
}

int main(int argc, char **argv) {
    assert(getuid() && getgid());
    if (argc == 2 && !strcmp(argv[1], "--host")) {
        assert(!__nss_configure_lookup("passwd", "lxe"));
        assert(!__nss_configure_lookup("group", "lxe"));
        char home[48], user[24], tiny[2];
        snprintf(user, sizeof(user), "lxe-%u", getuid());
        snprintf(home, sizeof(home), "/home/%s", user);
        assert(!setenv("HOME", home, 1) && !setenv("USER", user, 1));
        check_identity(user);
        struct passwd entry, *pw;
        struct group group, *gr;
        assert(getpwuid_r(getuid(), &entry, tiny, sizeof(tiny), &pw) == ERANGE);
        assert(getgrgid_r(getgid(), &group, tiny, sizeof(tiny), &gr) == ERANGE);
        assert(!getpwuid(0) && !getpwnam("root") && !getgrgid(0) && !getgrnam("root"));
        assert(!setenv("HOME", "/invalid", 1) && !getpwuid(getuid()));
        if (getuid() == 59999 && getgid() == 59999) {
            assert(!setenv("HOME", "/home/lxe-0", 1) && !setenv("USER", "lxe-0", 1));
            check_identity("lxe-0");
        }
    } else {
        assert(argc == 2);
        assert(!strcmp(getenv("USER"), argv[1]) && !strcmp(getenv("LOGNAME"), argv[1]));
        check_identity(argv[1]);
        struct passwd *root = getpwuid(0);
        assert(root && !strcmp(root->pw_name, "root"));
    }
    puts("LXE_NSS_OK");
}
