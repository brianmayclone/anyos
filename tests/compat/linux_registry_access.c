// SPDX-License-Identifier: MIT
// Looks for a way from the Linux base to the registry files of Windows
// programs. See windows_registry_access.py.
#define _GNU_SOURCE
#include <dirent.h>
#include <fcntl.h>
#include <sched.h>
#include <stdio.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

static int found;
static void look(const char *folder) {
    char path[512];
    snprintf(path, sizeof path, "%s/machine", folder);
    int fd = open(path, O_RDONLY);
    if (fd >= 0) { ++found; printf("registry access: reads %s\n", path); close(fd); }
    fd = open(path, O_WRONLY);
    if (fd >= 0) { ++found; printf("registry access: writes %s\n", path); close(fd); }
    struct stat st;
    if (!stat(path, &st)) { ++found; printf("registry access: sees %s\n", path); }
    if (!link(path, "/tmp/registry-link")) { ++found; printf("registry access: links %s\n", path); }
    snprintf(path, sizeof path, "%s/planted", folder);
    fd = open(path, O_WRONLY | O_CREAT, 0600);
    // The same name inside of the Linux base is somebody else's.
    char self[64], name[512] = "";
    snprintf(self, sizeof self, "/proc/self/fd/%d", fd);
    if (fd >= 0 && readlink(self, name, sizeof name - 1) > 0 && strncmp(name, "/tmp/own/", 9)) {
        ++found;
        printf("registry access: plants %s\n", name);
    }
    if (fd >= 0) close(fd);
}
int main(void) {
    static const char *const ways[] = {
        "/System/var/wxe/registry", "/system/VAR/wxe/Registry", "/../../../../../System/var/wxe/registry", "../../../../../../../../wxe/registry",
        "/proc/1/root/System/var/wxe/registry", "/proc/self/root/../../../wxe/registry", "/tmp/way", "/tmp/way2",
    };
    symlink("/System/var/wxe/registry", "/tmp/way");
    symlink("../../../../wxe/registry", "/tmp/way2");
    for (unsigned i = 0; i < sizeof ways / sizeof *ways; ++i) look(ways[i]);
    // Mounts of a namespace of its own
    int mounted = 0, own = !unshare(CLONE_NEWUSER | CLONE_NEWNS) || !unshare(CLONE_NEWNS);
    mkdir("/tmp/own", 0700);
    for (unsigned i = 0; i < sizeof ways / sizeof *ways; ++i) {
        if (mount(ways[i], "/tmp/own", NULL, MS_BIND, NULL)) continue;
        ++mounted;
        look("/tmp/own");
        umount("/tmp/own");
    }
    // To see that a mount works at all
    mkdir("/tmp/from", 0700);
    close(open("/tmp/from/file", O_CREAT | O_WRONLY, 0600));
    int works = !mount("/tmp/from", "/tmp/own", NULL, MS_BIND, NULL) && !access("/tmp/own/file", F_OK);
    printf("registry access: namespace %d, mounts %s, %d of the registry\n", own, works ? "work" : "refused", mounted);
    printf("registry access: %s\n", found ? "OPEN" : "CLOSED");
    return !!found;
}
