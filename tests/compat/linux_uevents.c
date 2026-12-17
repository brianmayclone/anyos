// SPDX-License-Identifier: MIT
// Compare kernel and libudev subscriptions in the same disposable LXE guest.
#define _GNU_SOURCE
#include <errno.h>
#include <linux/netlink.h>
#include <poll.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

// Link the stable ABI directly, so the host only needs libudev.so.1.
struct udev;
struct udev_monitor;
struct udev_device;
extern struct udev *udev_new(void);
extern struct udev *udev_unref(struct udev *);
extern struct udev_monitor *udev_monitor_new_from_netlink(struct udev *, const char *);
extern int udev_monitor_filter_add_match_subsystem_devtype(struct udev_monitor *, const char *, const char *);
extern int udev_monitor_enable_receiving(struct udev_monitor *);
extern int udev_monitor_get_fd(struct udev_monitor *);
extern struct udev_monitor *udev_monitor_unref(struct udev_monitor *);
extern struct udev_device *udev_monitor_receive_device(struct udev_monitor *);
extern const char *udev_device_get_action(struct udev_device *);
extern const char *udev_device_get_devpath(struct udev_device *);
extern unsigned long long udev_device_get_seqnum(struct udev_device *);
extern struct udev_device *udev_device_unref(struct udev_device *);

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "LXE_UEVENT_FAIL line %d errno %d\n", __LINE__, errno); return 1; \
} } while (0)

static int observe(int fd, struct udev_monitor *mon, const char *action) {
    char data[1024], peek[16];
    struct sockaddr_nl src = {0};
    struct iovec io = { data, sizeof(data) };
    union { struct cmsghdr align; char data[CMSG_SPACE(sizeof(struct ucred))]; } control;
    struct msghdr msg = { .msg_name=&src, .msg_namelen=sizeof(src), .msg_iov=&io,
        .msg_iovlen=1, .msg_control=control.data, .msg_controllen=sizeof(control.data) };
    struct pollfd wait = { .fd=fd, .events=POLLIN };
    CHECK(poll(&wait, 1, 15000) == 1 && (wait.revents & POLLIN));
    ssize_t expected = recv(fd, peek, sizeof(peek), MSG_PEEK | MSG_TRUNC);
    CHECK(expected > (ssize_t)sizeof(peek) && expected < (ssize_t)sizeof(data));
    CHECK(recvmsg(fd, &msg, 0) == expected && !memcmp(data, peek, sizeof(peek)));
    CHECK(!msg.msg_flags && src.nl_pid == 0 && src.nl_groups == 1);
    struct cmsghdr *c = CMSG_FIRSTHDR(&msg);
    CHECK(c && c->cmsg_level == SOL_SOCKET && c->cmsg_type == SCM_CREDENTIALS);
    struct ucred *cred = (struct ucred *)CMSG_DATA(c);
    CHECK(c->cmsg_len == CMSG_LEN(sizeof(*cred)) && !cred->pid && !cred->uid && !cred->gid);
    data[expected] = '\0';
    CHECK(!strncmp(data, action, strlen(action)) && data[strlen(action)] == '@');
    struct udev_device *dev = udev_monitor_receive_device(mon);
    CHECK(dev && !strcmp(udev_device_get_action(dev), action));
    CHECK(!strcmp(udev_device_get_devpath(dev), data + strlen(action) + 1));
    char seq[48];
    int n = snprintf(seq, sizeof(seq), "SEQNUM=%llu", udev_device_get_seqnum(dev));
    CHECK(memmem(data, expected, seq, n + 1));
    udev_device_unref(dev);
    printf("LXE_UEVENT_%s\n", action);
    fflush(stdout);
    return 0;
}

int main(int argc, char **argv) {
    int fd = socket(AF_NETLINK, SOCK_DGRAM|SOCK_NONBLOCK|SOCK_CLOEXEC, NETLINK_KOBJECT_UEVENT);
    CHECK(fd >= 0);
    int one = 1;
    CHECK(!setsockopt(fd, SOL_SOCKET, SO_PASSCRED, &one, sizeof(one)));
    struct sockaddr_nl addr = { .nl_family=AF_NETLINK, .nl_groups=1 };
    CHECK(!bind(fd, (struct sockaddr *)&addr, sizeof(addr)));
    socklen_t len = sizeof(addr);
    CHECK(!getsockname(fd, (struct sockaddr *)&addr, &len));
    CHECK(len == sizeof(addr) && addr.nl_pid && addr.nl_groups == 1);
    struct udev *udev = udev_new();
    CHECK(udev);
    struct udev_monitor *mon = udev_monitor_new_from_netlink(udev, "kernel");
    CHECK(mon && udev_monitor_get_fd(mon) >= 0);
    CHECK(udev_monitor_filter_add_match_subsystem_devtype(mon, "usb", "usb_device") == 0);
    CHECK(udev_monitor_enable_receiving(mon) == 0);
    struct pollfd polls[2] = {{ .fd=fd, .events=POLLIN },
        { .fd=udev_monitor_get_fd(mon), .events=POLLIN }};
    CHECK(!poll(polls, 2, 0));
    CHECK(recv(fd, &addr, sizeof(addr), 0) < 0 && errno == EAGAIN);
    CHECK(send(fd, "test", 4, 0) < 0 && errno == EOPNOTSUPP);
    if (argc == 2 && !strcmp(argv[1], "hotplug")) {
        puts("LXE_UEVENT_READY");
        fflush(stdout);
        CHECK(!observe(fd, mon, "add"));
        CHECK(!observe(fd, mon, "remove"));
    }
    udev_monitor_unref(mon);
    udev_unref(udev);
    close(fd);
    puts("LXE_UEVENT_OK");
    return 0;
}
