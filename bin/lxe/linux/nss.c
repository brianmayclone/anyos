// SPDX-License-Identifier: MIT
// glibc NSS fallback for the account of anyOS that runs a Linux program: its
// name, number and home folder. No other accounts, no list of them, credential
// changes, password authentication or group grants.
#define _GNU_SOURCE
#include <errno.h>
#include <grp.h>
#include <nss.h>
#include <pwd.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

// See user.c.
enum { ADMINISTRATOR = 59999 };
// handlers/commands.rs in the kernel
enum { SYS_AOS = 0x4159434d, OWN_NAME = 4 };

struct identity {
    uid_t uid;
    gid_t gid;
    // `user` is always there, `name` is the one that people see.
    char user[24], home[32], group[24], name[33];
};

// Debian's own accounts come first, so theirs is not the name of this one.
static int taken(const char *name) {
    FILE *file = fopen("/etc/passwd", "re");
    if (!file) return 1;
    char buf[1024];
    struct passwd entry, *found;
    int same = 0, end = 0;
    while (!same && !(end = fgetpwent_r(file, &entry, buf, sizeof(buf), &found)))
        same = !strcmp(entry.pw_name, name);
    fclose(file);
    // Whatever is behind a line that does not fit could be this name.
    return same || end != ENOENT;
}

// The name of the account at the sign-in screen, if Linux programs can use it.
static void own_name(struct identity *id) {
    strcpy(id->name, id->user);
    // A filter could end the program for a call that it does not know.
    if (id->uid == ADMINISTRATOR || prctl(PR_GET_SECCOMP, 0L, 0L, 0L, 0L)) return;
    char name[33] = {0};
    int before = errno;
    long length = syscall(SYS_AOS, OWN_NAME, name, sizeof(name) - 1);
    errno = before;
    if (length < 1 || length >= (long)sizeof(name)) return;
    for (long i = 0; i < length; i++) {
        char c = name[i];
        int letter = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_';
        if (!letter && (!i || !((c >= '0' && c <= '9') || c == '-' || c == '.'))) return;
    }
    if (!taken(name)) memcpy(id->name, name, sizeof(name));
}

static int current(struct identity *id) {
    id->uid = getuid();
    id->gid = getgid();
    if (!id->uid || id->uid >= 65535 || !id->gid || id->gid >= 65535 ||
        id->uid != geteuid() || id->gid != getegid())
        return 0;

    // The user for programs of root has the home folder and the name of root's
    // Linux programs. Never trust an arbitrary path or derive a UID, GID or
    // supplementary membership from the environment.
    const char *home = secure_getenv("HOME");
    unsigned caller = id->uid;
    if (caller == ADMINISTRATOR) caller = 0;
    snprintf(id->user, sizeof(id->user), "lxe-%u", caller);
    snprintf(id->home, sizeof(id->home), "/home/%s", id->user);
    snprintf(id->group, sizeof(id->group), "lxe-%u", id->gid);
    return home && !strcmp(home, id->home);
}

static enum nss_status small(int *error) {
    *error = ERANGE;
    return NSS_STATUS_TRYAGAIN;
}

static enum nss_status account(const struct identity *id, const char *called, struct passwd *out,
                               char *buf, size_t size, int *error) {
    // Terminals and tmux start it. The password "!" lets nobody sign in.
    static const char shell[] = "/bin/bash";
    size_t name = strlen(called) + 1, dir = strlen(id->home) + 1;
    if (size < name + dir + sizeof(shell) + 2) return small(error);
    out->pw_uid = id->uid;
    out->pw_gid = id->gid;
    out->pw_name = memcpy(buf, called, name);
    out->pw_dir = memcpy(buf + name, id->home, dir);
    out->pw_shell = memcpy(buf + name + dir, shell, sizeof(shell));
    out->pw_passwd = memcpy(buf + name + dir + sizeof(shell), "!", 2);
    out->pw_gecos = out->pw_passwd + 1;
    return NSS_STATUS_SUCCESS;
}

enum nss_status _nss_lxe_getpwuid_r(uid_t uid, struct passwd *out, char *buf,
                                     size_t size, int *error) {
    struct identity id;
    if (!current(&id) || id.uid != uid) return NSS_STATUS_NOTFOUND;
    own_name(&id);
    return account(&id, id.name, out, buf, size, error);
}

enum nss_status _nss_lxe_getpwnam_r(const char *name, struct passwd *out, char *buf,
                                    size_t size, int *error) {
    struct identity id;
    if (!current(&id)) return NSS_STATUS_NOTFOUND;
    if (!strcmp(name, id.user)) return account(&id, id.user, out, buf, size, error);
    own_name(&id);
    if (strcmp(name, id.name)) return NSS_STATUS_NOTFOUND;
    return account(&id, id.name, out, buf, size, error);
}

static enum nss_status primary_group(const struct identity *id, struct group *out,
                                     char *buf, size_t size, int *error) {
    size_t pad = -(uintptr_t)buf % _Alignof(char *);
    size_t name = strlen(id->group) + 1;
    if (size < pad + sizeof(char *) + name + 2) return small(error);
    out->gr_gid = id->gid;
    out->gr_mem = (char **)(buf + pad);
    out->gr_mem[0] = NULL;
    out->gr_name = memcpy(buf + pad + sizeof(char *), id->group, name);
    out->gr_passwd = memcpy(out->gr_name + name, "!", 2);
    return NSS_STATUS_SUCCESS;
}

enum nss_status _nss_lxe_getgrgid_r(gid_t gid, struct group *out, char *buf,
                                    size_t size, int *error) {
    struct identity id;
    if (!current(&id) || id.gid != gid) return NSS_STATUS_NOTFOUND;
    return primary_group(&id, out, buf, size, error);
}

enum nss_status _nss_lxe_getgrnam_r(const char *name, struct group *out, char *buf,
                                    size_t size, int *error) {
    struct identity id;
    if (!current(&id) || strcmp(name, id.group)) return NSS_STATUS_NOTFOUND;
    return primary_group(&id, out, buf, size, error);
}
