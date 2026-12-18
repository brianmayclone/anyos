// SPDX-License-Identifier: MIT
// glibc NSS fallback for a desktop session started by lxe-user. No account
// enumeration, credential changes, password authentication or group grants.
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
#include <unistd.h>

struct identity {
    uid_t uid;
    gid_t gid;
    char user[24], home[32], group[24];
};

static int current(struct identity *id) {
    id->uid = getuid();
    id->gid = getgid();
    if (!id->uid || id->uid >= 65535 || !id->gid || id->gid >= 65535 ||
        id->uid != geteuid() || id->gid != getegid() ||
        prctl(PR_GET_NO_NEW_PRIVS, 0L, 0L, 0L, 0L) != 1)
        return 0;

    // Linux UID 1000 can also be the dropped root desktop. Only select
    // between the two launcher-defined home names, never trust an arbitrary
    // path or derive a UID, GID or supplementary membership from the environment.
    const char *home = secure_getenv("HOME");
    unsigned caller = id->uid;
    if (caller == 1000 && id->gid == 1000 && home && !strcmp(home, "/home/lxe-0"))
        caller = 0;
    snprintf(id->user, sizeof(id->user), "lxe-%u", caller);
    snprintf(id->home, sizeof(id->home), "/home/%s", id->user);
    snprintf(id->group, sizeof(id->group), "lxe-%u", id->gid);
    return home && !strcmp(home, id->home);
}

static enum nss_status small(int *error) {
    *error = ERANGE;
    return NSS_STATUS_TRYAGAIN;
}

static enum nss_status account(const struct identity *id, struct passwd *out,
                               char *buf, size_t size, int *error) {
    static const char shell[] = "/usr/sbin/nologin";
    size_t name = strlen(id->user) + 1, dir = strlen(id->home) + 1;
    if (size < name + dir + sizeof(shell) + 2) return small(error);
    out->pw_uid = id->uid;
    out->pw_gid = id->gid;
    out->pw_name = memcpy(buf, id->user, name);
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
    return account(&id, out, buf, size, error);
}

enum nss_status _nss_lxe_getpwnam_r(const char *name, struct passwd *out, char *buf,
                                    size_t size, int *error) {
    struct identity id;
    if (!current(&id) || strcmp(name, id.user)) return NSS_STATUS_NOTFOUND;
    return account(&id, out, buf, size, error);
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
