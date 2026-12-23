// SPDX-License-Identifier: MIT
// Removing the files that a directory stream has returned must not make it
// skip others. rmSync(path, {recursive: true}) in Node depends on it.
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

enum { FILES = 1500 };

int main(void) {
    char dir[64], path[128];
    int removed = 0, bad = 0;
    snprintf(dir, sizeof dir, "/tmp/readdir-remove-%d", getpid());
    if (mkdir(dir, 0755)) { perror("mkdir"); return 1; }
    for (int i = 0; i < FILES; i++) {
        snprintf(path, sizeof path, "%s/file-with-a-longer-name-%04d", dir, i);
        int fd = open(path, O_CREAT | O_WRONLY, 0644);
        if (fd < 0) { perror(path); return 1; }
        close(fd);
    }
    DIR *d = opendir(dir);
    for (struct dirent *e; (e = readdir(d));) {
        if (e->d_name[0] == '.') continue;
        removed++;
        if (unlinkat(dirfd(d), e->d_name, 0)) { perror(e->d_name); bad = 1; }
    }
    if (removed != FILES) { printf("saw %d of %d files\n", removed, FILES); bad = 1; }
    // A rewound stream shows the directory as it is now.
    int fd = openat(dirfd(d), "new", O_CREAT | O_WRONLY, 0644), seen = 0;
    close(fd);
    rewinddir(d);
    for (struct dirent *e; (e = readdir(d));) seen += e->d_name[0] != '.';
    if (seen != 1) { printf("%d files after rewinddir\n", seen); bad = 1; }
    unlinkat(dirfd(d), "new", 0);
    closedir(d);
    if (rmdir(dir)) { perror("rmdir"); bad = 1; }
    puts(bad ? "linux-readdir-remove: FAIL" : "linux-readdir-remove: PASS");
    return bad;
}
