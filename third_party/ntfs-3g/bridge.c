/* SPDX-License-Identifier: GPL-2.0-or-later */
/* Only the native planner's private socket is exposed to libntfs. */
#include "config.h"
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/stat.h>
#include <sys/ioctl.h>
#include <linux/fs.h>
#include <stdint.h>
#include <unistd.h>
#include <fcntl.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include "types.h"
#include "device.h"

static int connection = -1;
static uint64_t device_size, position;
static int failed;

static int exact(void *data, size_t count, int sending)
{
    unsigned char *p = data;
    while (count) {
        ssize_t n = sending ? send(connection, p, count, MSG_NOSIGNAL)
                            : read(connection, p, count);
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0) {
            failed = 1;
            errno = EIO;
            return -1;
        }
        p += n;
        count -= n;
    }
    return 0;
}

/* Both sides use little-endian x86-64. */
static int request(uint32_t op, uint32_t count, uint64_t offset,
                   void *data, uint64_t *value)
{
    unsigned char req[16], reply[12];
    uint32_t status;
    if (failed) {
        errno = EIO;
        return -1;
    }
    memcpy(req, &op, 4);
    memcpy(req + 4, &count, 4);
    memcpy(req + 8, &offset, 8);
    if (exact(req, sizeof(req), 1) || (op == 2 && exact(data, count, 1))
        || exact(reply, sizeof(reply), 0))
        return -1;
    memcpy(&status, reply, 4);
    memcpy(value, reply + 4, 8);
    if (status || ((op == 1 || op == 2) && *value != count)) {
        failed = 1;
        errno = EIO;
        return -1;
    }
    return op == 1 ? exact(data, count, 0) : 0;
}

static int bridge_open(struct ntfs_device *dev, int flags)
{
    if (NDevOpen(dev) || connection < 0) {
        errno = EBUSY;
        return -1;
    }
    position = 0;
    NDevSetOpen(dev);
    if ((flags & O_ACCMODE) == O_RDONLY)
        NDevSetReadOnly(dev);
    return 0;
}

static int bridge_sync(struct ntfs_device *dev)
{
    uint64_t value;
    if (request(4, 0, 0, NULL, &value))
        return -1;
    NDevClearDirty(dev);
    return 0;
}

static int bridge_close(struct ntfs_device *dev)
{
    int result = NDevDirty(dev) ? bridge_sync(dev) : 0;
    NDevClearOpen(dev);
    return result;
}

static s64 bridge_seek(struct ntfs_device *dev, s64 offset, int whence)
{
    (void)dev;
    int64_t base, next;
    switch (whence) {
    case SEEK_SET: base = 0; break;
    case SEEK_CUR: base = position; break;
    case SEEK_END: base = device_size; break;
    default: errno = EINVAL; return -1;
    }
    if (__builtin_add_overflow(base, offset, &next) || next < 0
        || (uint64_t)next > device_size) {
        errno = EINVAL;
        return -1;
    }
    position = next;
    return next;
}

static s64 transfer(struct ntfs_device *dev, void *data, s64 count,
                    s64 offset, uint32_t op)
{
    if (count < 0 || offset < 0 || (uint64_t)offset > device_size
        || (uint64_t)count > device_size - (uint64_t)offset) {
        errno = EINVAL;
        return -1;
    }
    if (op == 2 && NDevReadOnly(dev)) {
        errno = EROFS;
        return -1;
    }
    unsigned char *bytes = data;
    s64 done = 0;
    while (done < count) {
        uint32_t chunk = count - done > 65536 ? 65536 : count - done;
        uint64_t value;
        if (request(op, chunk, offset + done, bytes + done, &value))
            return -1;
        done += chunk;
    }
    if (op == 2 && done)
        NDevSetDirty(dev);
    return done;
}

static s64 bridge_pread(struct ntfs_device *dev, void *data, s64 count, s64 offset)
{
    return transfer(dev, data, count, offset, 1);
}
static s64 bridge_pwrite(struct ntfs_device *dev, const void *data, s64 count, s64 offset)
{
    return transfer(dev, (void *)data, count, offset, 2);
}
static s64 bridge_read(struct ntfs_device *dev, void *data, s64 count)
{
    s64 n = bridge_pread(dev, data, count, position);
    if (n > 0)
        position += n;
    return n;
}
static s64 bridge_write(struct ntfs_device *dev, const void *data, s64 count)
{
    s64 n = bridge_pwrite(dev, data, count, position);
    if (n > 0)
        position += n;
    return n;
}
static int bridge_stat(struct ntfs_device *dev, struct stat *st)
{
    (void)dev;
    memset(st, 0, sizeof(*st));
    st->st_mode = S_IFREG | 0600;
    st->st_size = device_size;
    st->st_blksize = 512;
    st->st_blocks = device_size / 512;
    return 0;
}
static int bridge_ioctl(struct ntfs_device *dev, unsigned long op, void *arg)
{
    (void)dev;
    switch (op) {
    case BLKGETSIZE64: *(uint64_t *)arg = device_size; return 0;
    case BLKSSZGET: *(int *)arg = 512; return 0;
    default: errno = ENOTTY; return -1;
    }
}

struct ntfs_device_operations ntfs_device_unix_io_ops = {
    .open = bridge_open, .close = bridge_close, .seek = bridge_seek,
    .read = bridge_read, .write = bridge_write,
    .pread = bridge_pread, .pwrite = bridge_pwrite,
    .sync = bridge_sync, .stat = bridge_stat, .ioctl = bridge_ioctl,
};

extern int anyos_ntfsresize_main(int argc, char **argv);
int main(int argc, char **argv)
{
    if (argc != 3 || argv[2][0] < '0' || argv[2][0] > '9'
        || strspn(argv[2], "0123456789") != strlen(argv[2]))
        return 1;
    char *end;
    errno = 0;
    uint64_t new_size = strtoull(argv[2], &end, 10);
    if (errno || *end || new_size < 512 || new_size > INT64_MAX)
        return 1;
    struct sockaddr_un addr = { .sun_family = AF_UNIX };
    if (strlen(argv[1]) >= sizeof(addr.sun_path))
        return 1;
    strcpy(addr.sun_path, argv[1]);
    connection = socket(AF_UNIX, SOCK_STREAM, 0);
    if (connection < 0 || connect(connection, (struct sockaddr *)&addr, sizeof(addr))) {
        perror("NTFS planner connection");
        return 1;
    }
    if (request(3, 0, 0, NULL, &device_size) || device_size > INT64_MAX
        || new_size >= device_size || new_size % 512 || device_size % 512)
        return 1;
    int sink = open("/dev/null", O_WRONLY);
    if (sink < 0 || dup2(sink, STDOUT_FILENO) < 0 || dup2(sink, STDERR_FILENO) < 0)
        return 1;
    close(sink);
    char *args[] = { "ntfsresize", "--no-progress-bar", "--size", argv[2],
                     "anyos-selected-volume", NULL };
    int result = anyos_ntfsresize_main(5, args);
    close(connection);
    return failed ? 1 : result;
}
