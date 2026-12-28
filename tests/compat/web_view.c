/* A program that shows a web page with the service `webview`, as Android and
 * Mac apps do. Checks the picture, a click, scrolling and a script.
 *
 * usage: web_view SOCKET [PICTURE.bmp]    (a name with @ is an abstract one)
 *
 * cc -static -O2 -Wall -Ilibs/libwebwire/include tests/compat/web_view.c */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <time.h>
#include <unistd.h>

#include "webwire.h"

enum { WIDTH = 400, HEIGHT = 300, VIEW = 1 };

static int peer;
static uint32_t stride, count, memory_number;
static uint32_t *pixels;
static uint32_t shown;                  /* the last picture */
static char title[256];
static int32_t scroll_y;
static uint32_t content_height;
static char result[4096];
static int answered;

static void fail(const char *what)
{
    printf("WEBVIEW_FAILED %s (%s)\n", what, strerror(errno));
    exit(1);
}

static double now(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void get(void *to, size_t length)
{
    for (char *at = to; length;) {
        ssize_t n = read(peer, at, length);
        if (n <= 0)
            fail("the service has gone");
        at += n;
        length -= n;
    }
}

static void put(const void *from, size_t length)
{
    for (const char *at = from; length;) {
        ssize_t n = write(peer, at, length);
        if (n <= 0)
            fail("write");
        at += n;
        length -= n;
    }
}

/* A message whose content consists of numbers and, at the end, texts. */
static void ask(uint16_t kind, uint32_t task, const uint32_t *numbers, int amount, const char *const *texts, int lines)
{
    uint32_t length = amount * 4;
    for (int i = 0; i < lines; i++)
        length += 4 + strlen(texts[i]);
    uint32_t head[4] = {length, kind, VIEW, task};
    put(head, sizeof head);
    put(numbers, amount * 4);
    for (int i = 0; i < lines; i++) {
        uint32_t size = strlen(texts[i]);
        put(&size, 4);
        put(texts[i], size);
    }
}

static void take_memory(const uint32_t *content)
{
    char byte, control[CMSG_SPACE(sizeof(int))];
    struct iovec part = {&byte, 1};
    struct msghdr message = {.msg_iov = &part, .msg_iovlen = 1, .msg_control = control, .msg_controllen = sizeof control};
    int fd;

    if (recvmsg(peer, &message, 0) != 1 || byte)
        fail("no byte after the memory");
    struct cmsghdr *rights = CMSG_FIRSTHDR(&message);
    if (!rights || rights->cmsg_type != SCM_RIGHTS)
        fail("no descriptor");
    memcpy(&fd, CMSG_DATA(rights), sizeof fd);
    memory_number = content[0];
    if (content[1] != WIDTH || content[2] != HEIGHT)
        fail("size of the memory");
    stride = content[3] / 4;
    count = content[4];
    size_t size = (size_t)content[3] * HEIGHT * count;
    pixels = mmap(NULL, size, PROT_READ, MAP_SHARED, fd, 0);
    if (pixels == MAP_FAILED)
        fail("mmap");
    /* Otherwise the service could be made to write beyond the end. */
    if (ftruncate(fd, 4096) == 0)
        fail("the memory can shrink");
    close(fd);
}

static const uint32_t *text(const uint32_t *at, char *to, size_t room)
{
    size_t size = *at++;
    snprintf(to, room, "%.*s", (int)size, (const char *)at);
    return (const uint32_t *)((const char *)at + size);
}

/* Handle one message. Returns its kind. */
static int next(void)
{
    static uint32_t content[1 << 16];
    uint32_t head[4];

    get(head, sizeof head);
    if (head[0] > sizeof content)
        fail("long message");
    get(content, head[0]);
    switch (head[1] & 0xffff) {
    case WEBWIRE_REPORT_MEMORY:
        take_memory(content);
        break;
    case WEBWIRE_REPORT_PICTURE:
        shown = content[1];
        if (content[0] != memory_number || shown >= count)
            fail("number of the picture");
        break;
    case WEBWIRE_REPORT_STATE: {
        char address[256];
        uint32_t rest[8];
        memcpy(rest, text(text(content, address, sizeof address), title, sizeof title), sizeof rest);
        scroll_y = rest[4];
        content_height = rest[6];
        break;
    }
    case WEBWIRE_REPORT_SCRIPT_RESULT: {
        const uint32_t *error = text(content, result, sizeof result);
        if (*error)
            text(error, result, sizeof result);
        answered = head[3];
        break;
    }
    case WEBWIRE_REPORT_UNSUPPORTED:
        fail("unsupported");
    }
    return head[1] & 0xffff;
}

/* The program reads a picture and gives it back at once. */
static void await_color(int x, int y, uint32_t color, const char *what)
{
    double start = now();
    for (;;) {
        if (next() != WEBWIRE_REPORT_PICTURE)
            continue;
        uint32_t seen = pixels[(shown * HEIGHT + y) * stride + x];
        ask(WEBWIRE_REQUEST_PICTURE_READ, 0, (uint32_t[]){memory_number, shown}, 2, NULL, 0);
        if (seen == color)
            break;
        if (now() - start > 10000) {
            printf("%08x instead of %08x\n", seen, color);
            fail(what);
        }
    }
    printf("%s: %.1f ms\n", what, now() - start);
}

static const char *script(const char *source)
{
    static uint32_t task = 100;
    ask(WEBWIRE_REQUEST_RUN_SCRIPT, ++task, NULL, 0, &source, 1);
    while (answered != (int)task)
        next();
    return result;
}

static void save(const char *path)
{
    FILE *file = fopen(path, "wb");
    if (!file)
        fail(path);
    uint32_t row = WIDTH * 4, header[] = {54 + row * HEIGHT, 0, 54, 40, WIDTH, HEIGHT, 1 | 32 << 16, 0, 0, 0, 0, 0, 0};
    fwrite("BM", 1, 2, file);
    fwrite(header, sizeof header, 1, file);
    for (int y = HEIGHT; y--;)
        fwrite(pixels + (shown * HEIGHT + y) * stride, row, 1, file);
    fclose(file);
}

int main(int argc, char **argv)
{
    static const char *const page[] = {
        "<!doctype html><title>Page of a program</title><style>body{margin:0;height:1200px;"
        "background:linear-gradient(#ffffff,#8899ff) fixed;font-family:sans-serif}"
        "button{display:block;width:200px;height:60px;border:0;background:#ff0000;color:white;font-size:20px}"
        "p{margin:12px}</style>"
        "<button onclick=\"this.style.background='#00ff00';this.textContent='Pressed'\">Press</button>"
        "<p>This text comes from an <b>app</b>, the picture from the service of anyOS.</p>",
        "https://example.test/app/", "text/html"};
    struct sockaddr_un address = {.sun_family = AF_UNIX};
    double start = now();

    if (argc < 2 || strlen(argv[1]) >= sizeof address.sun_path)
        fail("usage");
    strcpy(address.sun_path, argv[1]);
    socklen_t length = offsetof(struct sockaddr_un, sun_path) + strlen(argv[1]);
    if (argv[1][0] == '@')
        address.sun_path[0] = 0;
    else
        length++;
    /* The service may still be starting. */
    for (int i = 0;; i++) {
        peer = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
        if (connect(peer, (struct sockaddr *)&address, length) == 0)
            break;
        if (i == 100)
            fail("connect");
        close(peer);
        usleep(50000);
    }
    ask(WEBWIRE_REQUEST_HELLO, 0, (uint32_t[]){WEBWIRE_VERSION}, 1, NULL, 0);
    if (next() != WEBWIRE_REPORT_WELCOME)
        fail("welcome");
    ask(WEBWIRE_REQUEST_OPEN, 0, (uint32_t[]){WIDTH, HEIGHT, 1000, 0xffffffff}, 4, NULL, 0);
    ask(WEBWIRE_REQUEST_LOAD_TEXT, 0, NULL, 0, page, 3);
    await_color(10, 5, 0xffff0000, "first picture");
    printf("since the start: %.1f ms\n", now() - start);
    if (strcmp(title, "Page of a program"))
        fail(title);

    for (uint32_t action = 0; action < 3; action++)
        ask(WEBWIRE_REQUEST_POINTER, 0, (uint32_t[]){action, 0, 20000, 20000, 1000}, 5, NULL, 0);
    await_color(10, 5, 0xff00ff00, "click");
    if (argc > 2)
        save(argv[2]);
    if (strcmp(script("[document.querySelector('button').textContent, location.href, 6 * 7]"),
               "[\"Pressed\",\"https://example.test/app/\",42]"))
        fail(result);
    printf("script: %s\n", result);
    script("document.body.style.background = '#0000ff'");
    ask(WEBWIRE_REQUEST_SCROLL, 0, (uint32_t[]){0, 100, 1}, 3, NULL, 0);
    await_color(10, 5, 0xff0000ff, "scroll");
    if (scroll_y != 100 || content_height != 1200)
        fail("place of the page");
    puts("WEBVIEW_OK");
    return 0;
}
