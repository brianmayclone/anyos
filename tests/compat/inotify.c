// LXE regression for the path-based inotify subset.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { perror(#expr); return 1; } } while (0)

// IDEs install many watches and replace targets while rebuilding caches.
static int project(void) {
    char dir[] = "/tmp/watches-XXXXXX", path[80], renamed[80];
    enum { count = 320 };
    int watches[count], in = inotify_init1(IN_NONBLOCK);
    CHECK(in >= 0 && mkdtemp(dir));
    for (int i = 0; i < count; ++i) {
        snprintf(path, sizeof(path), "%s/%d", dir, i);
        int fd = open(path, O_CREAT | O_WRONLY | O_EXCL, 0600);
        CHECK(fd >= 0 && close(fd) == 0);
        watches[i] = inotify_add_watch(in, path, IN_MOVE_SELF | IN_OPEN);
        CHECK(watches[i] > 0);
    }
    int last = watches[count - 1];
    snprintf(renamed, sizeof(renamed), "%s/moved", dir);
    CHECK(!rename(path, renamed));
    CHECK(inotify_add_watch(in, renamed, IN_OPEN) == last);
    int fd = open(renamed, O_RDONLY);
    CHECK(fd >= 0 && !close(fd));
    CHECK(!inotify_rm_watch(in, last));
    struct inotify_event events[3];
    CHECK(read(in, events, sizeof(events)) == sizeof(events));
    CHECK(events[0].wd == last && events[0].mask == IN_MOVE_SELF);
    CHECK(events[1].wd == last && events[1].mask == IN_OPEN);
    CHECK(events[2].wd == last && events[2].mask == IN_IGNORED);
    CHECK(!close(in) && !unlink(renamed));
    for (int i = 0; i < count - 1; ++i) {
        snprintf(path, sizeof(path), "%s/%d", dir, i);
        CHECK(!unlink(path));
    }
    CHECK(!rmdir(dir));
    return 0;
}

// Directories, links and rights: what a file manager follows.
static int tree(void) {
    char dir[] = "/tmp/tree-XXXXXX", a[80], b[80], c[80], d[80];
    CHECK(mkdtemp(dir));
    snprintf(a, sizeof(a), "%s/a", dir); snprintf(b, sizeof(b), "%s/b", dir);
    snprintf(c, sizeof(c), "%s/c", dir); snprintf(d, sizeof(d), "%s/d", dir);
    int in = inotify_init1(IN_NONBLOCK);
    CHECK(in >= 0 && inotify_add_watch(in, dir, IN_CREATE | IN_DELETE | IN_MOVE | IN_ATTRIB | IN_ONLYDIR) > 0);
    CHECK(!mkdir(a, 0700) && !rename(a, b) && !chmod(b, 0755) && !symlink("b", c));
    CHECK(!link(c, d) && !rmdir(b) && !unlink(c) && !unlink(d));
    static const struct { unsigned mask; char name; } want[] = {
        {IN_CREATE | IN_ISDIR, 'a'}, {IN_MOVED_FROM | IN_ISDIR, 'a'}, {IN_MOVED_TO | IN_ISDIR, 'b'},
        {IN_ATTRIB | IN_ISDIR, 'b'}, {IN_CREATE, 'c'}, {IN_CREATE, 'd'},
        {IN_DELETE | IN_ISDIR, 'b'}, {IN_DELETE, 'c'}, {IN_DELETE, 'd'}};
    char data[4096] __attribute__((aligned(8)));
    int bytes = read(in, data, sizeof(data)), at = 0;
    for (unsigned i = 0; i < sizeof(want) / sizeof(*want); ++i) {
        // Linux also tells of the changed number of links.
        struct inotify_event *e;
        do {
            e = (void *)(data + at);
            CHECK(at < bytes);
            at += sizeof(*e) + e->len;
        } while (e->mask == IN_ATTRIB);
        if (e->mask != want[i].mask || e->name[0] != want[i].name) {
            printf("event %u: %x %s\n", i, e->mask, e->name);
            return 1;
        }
    }
    CHECK(!close(in) && !rmdir(dir));
    return 0;
}

int main(void) {
    CHECK(project() == 0);
    CHECK(tree() == 0);
    const char *path = "/tmp/watched-file", *renamed = "/tmp/watched-renamed";
    unlink(path);
    unlink(renamed);
    int in = inotify_init1(IN_NONBLOCK | IN_CLOEXEC);
    CHECK(in >= 0);
    int wd = inotify_add_watch(in, "/tmp", IN_CREATE | IN_OPEN | IN_MODIFY |
                               IN_CLOSE_WRITE | IN_MOVED_FROM | IN_MOVED_TO | IN_DELETE);
    CHECK(wd > 0);
    int alias = dup(in);
    CHECK(alias >= 0);
    char data[4096] __attribute__((aligned(8)));
    CHECK(read(in, data, sizeof(data)) == -1 && errno == EAGAIN);
    int file = open(path, O_WRONLY | O_CREAT | O_EXCL, 0600);
    CHECK(file >= 0);
    int once = inotify_add_watch(in, path, IN_MODIFY | IN_ONESHOT);
    CHECK(once > 0 && once != wd);
    CHECK(write(file, "a", 1) == 1);
    CHECK(close(file) == 0);
    CHECK(rename(path, renamed) == 0);
    CHECK(unlink(renamed) == 0);
    struct pollfd poller = {alias, POLLIN, 0};
    CHECK(poll(&poller, 1, 0) == 1 && (poller.revents & POLLIN));
    CHECK(read(alias, data, 4) == -1 && errno == EINVAL);
    int bytes = read(alias, data, sizeof(data));
    CHECK(bytes > 0);
    int observed = 0, onetime = 0;
    unsigned cookie = 0;
    for (int i = 0; i < bytes;) {
        struct inotify_event *e = (void *)(data + i);
        CHECK(i + sizeof(*e) + e->len <= (unsigned)bytes);
        if (e->wd == wd) {
            CHECK(e->len > 0);
            CHECK(!strcmp(e->name, (e->mask == IN_MOVED_TO || e->mask == IN_DELETE)
                         ? "watched-renamed" : "watched-file"));
            if (e->mask == IN_MOVED_FROM) cookie = e->cookie;
            if (e->mask == IN_MOVED_TO) CHECK(cookie && e->cookie == cookie);
            observed |= e->mask;
        } else {
            CHECK(e->wd == once && e->len == 0);
            onetime |= e->mask;
        }
        i += sizeof(*e) + e->len;
    }
    CHECK(observed == (IN_CREATE | IN_OPEN | IN_MODIFY | IN_CLOSE_WRITE |
                       IN_MOVED_FROM | IN_MOVED_TO | IN_DELETE));
    CHECK(onetime == (IN_MODIFY | IN_IGNORED));
    CHECK(poll(&poller, 1, 0) == 0);
    CHECK(inotify_rm_watch(in, once) < 0 && errno == EINVAL);
    CHECK(inotify_rm_watch(in, wd) == 0);
    CHECK(close(in) == 0);
    CHECK(read(alias, data, sizeof(data)) == sizeof(struct inotify_event));
    CHECK(((struct inotify_event *)data)->mask == IN_IGNORED);
    CHECK(close(alias) == 0);
    puts("LXE_INOTIFY_OK");
    return 0;
}
