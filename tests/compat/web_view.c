/* A program that shows a web page with the service `webview`, as Android and
 * Mac apps do. Checks the picture, a click, scrolling, a script and resizing.
 *
 * usage: web_view SOCKET [PICTURE.bmp | --expect-denied]    (a name with @ is an abstract one)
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

enum { VIEW = 1, CLOSED_TASK = 10 };
static uint32_t width = 400, height = 300;

static int peer;
static uint32_t stride, count, memory_number;
static uint32_t *pixels;
static size_t mapped;
static uint32_t shown;                  /* the last picture */
static char title[256], destination[256];
static uint32_t replace;
static int32_t scroll_y;
static uint32_t content_height;
static char result[4096];
static int answered, script_failed;
static uint32_t expected_unsupported;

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
    if (pixels) {
        if (content[0] == memory_number)
            fail("resize reused the memory number");
        if (munmap(pixels, mapped))
            fail("munmap");
    }
    memory_number = content[0];
    if (content[1] != width || content[2] != height || content[3] % 4 || content[3] < width * 4)
        fail("size of the memory");
    stride = content[3] / 4;
    count = content[4];
    mapped = (size_t)content[3] * height * count;
    pixels = mmap(NULL, mapped, PROT_READ, MAP_SHARED, fd, 0);
    if (pixels == MAP_FAILED)
        fail("mmap");
    /* Otherwise the service could be made to write beyond the end. */
    if (ftruncate(fd, 4096) == 0)
        fail("the memory can shrink");
    close(fd);
}

/* Text lengths may follow an odd number of UTF-8 bytes. */
static uint32_t text(const char **at, const char *end, char *to, size_t room)
{
    uint32_t size;
    if ((size_t)(end - *at) < sizeof size)
        fail("missing text length");
    memcpy(&size, *at, sizeof size);
    *at += sizeof size;
    if (size > (size_t)(end - *at) || size >= room)
        fail("invalid text length");
    memcpy(to, *at, size);
    to[size] = 0;
    *at += size;
    return size;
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
    const char *at = (const char *)content, *end = at + head[0];
    if (head[2] != VIEW)
        fail("wrong view");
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
        uint32_t rest[7];
        text(&at, end, address, sizeof address);
        text(&at, end, title, sizeof title);
        if ((size_t)(end - at) < sizeof rest)
            fail("short state");
        memcpy(rest, at, sizeof rest);
        scroll_y = rest[4];
        content_height = rest[6];
        break;
    }
    case WEBWIRE_REPORT_SCRIPT_RESULT: {
        char error[sizeof result];
        text(&at, end, result, sizeof result);
        script_failed = text(&at, end, error, sizeof error) != 0;
        if (script_failed)
            strcpy(result, error);
        answered = head[3];
        break;
    }
    case WEBWIRE_REPORT_NAVIGATION:
        text(&at, end, destination, sizeof destination);
        if (head[3] || head[1] >> 16 || end - at != sizeof replace)
            fail("navigation header or size");
        memcpy(&replace, at, sizeof replace);
        break;
    case WEBWIRE_REPORT_UNSUPPORTED:
        if (!expected_unsupported || head[3] != expected_unsupported || head[1] >> 16 != WEBWIRE_ANSWER)
            fail("unsupported");
        break;
    }
    return head[1] & 0xffff;
}

static void picture_read(void)
{
    ask(WEBWIRE_REQUEST_PICTURE_READ, 0, (uint32_t[]){memory_number, shown}, 2, NULL, 0);
}

/* Release intervening pictures while waiting for a different report. */
static int next_report(void)
{
    int kind;
    while ((kind = next()) == WEBWIRE_REPORT_PICTURE)
        picture_read();
    return kind;
}

static void save(const char *path);

static void await_color(uint32_t x, uint32_t y, uint32_t color, const char *what, const char *path)
{
    double start = now();
    for (;;) {
        if (next() != WEBWIRE_REPORT_PICTURE)
            continue;
        uint32_t seen = pixels[(shown * height + y) * stride + x];
        /* The service may reuse this picture as soon as we acknowledge it. */
        if (seen == color && path)
            save(path);
        picture_read();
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
        next_report();
    return result;
}

static void save(const char *path)
{
    FILE *file = fopen(path, "wb");
    if (!file)
        fail(path);
    uint32_t row = width * 4, header[] = {54 + row * height, 0, 54, 40, width, height, 1 | 32 << 16, 0, 0, 0, 0, 0, 0};
    fwrite("BM", 1, 2, file);
    fwrite(header, sizeof header, 1, file);
    for (int y = height; y--;)
        fwrite(pixels + (shown * height + y) * stride, row, 1, file);
    fclose(file);
}

static void reopen(void)
{
    const char *query = "document.title";
    ask(WEBWIRE_REQUEST_CLOSE, 0, NULL, 0, NULL, 0);
    expected_unsupported = CLOSED_TASK;
    ask(WEBWIRE_REQUEST_RUN_SCRIPT, CLOSED_TASK, NULL, 0, &query, 1);
    /* Drain reports of the old view before reusing its number. */
    for (;;) {
        int kind = next_report();
        if (kind == WEBWIRE_REPORT_UNSUPPORTED)
            break;
        if (kind != WEBWIRE_REPORT_STATE)
            fail("closed view still answered");
    }
    expected_unsupported = 0;
    if (munmap(pixels, mapped))
        fail("release closed view");
    pixels = NULL;
    count = 0;

    width = 240;
    height = 120;
    const char *page[] = {"<title>New</title><body style='background:#ff00ff'>New page", "", "text/html"};
    ask(WEBWIRE_REQUEST_OPEN, 0, (uint32_t[]){width, height, 1000, 0xffffffff}, 4, NULL, 0);
    ask(WEBWIRE_REQUEST_LOAD_TEXT, 0, NULL, 0, page, 3);
    await_color(10, 90, 0xffff00ff, "reopened picture", NULL);
    if (scroll_y || strcmp(title, "New") ||
        strcmp(script("[location.href, document.querySelector('button') === null]"),
               "[\"about:blank\",true]"))
        fail("reopened page");
    printf("reopened: %s %s\n", title, result);
}

static void resize_page(uint32_t new_width, uint32_t new_height, uint32_t color)
{
    /* Exercise a new mapping with padding at the end of each row. */
    width = new_width;
    height = new_height;
    ask(WEBWIRE_REQUEST_RESIZE, 0, (uint32_t[]){width, height, 1000}, 3, NULL, 0);
    while (next_report() != WEBWIRE_REPORT_MEMORY) {}
    if (stride <= width)
        fail("resize did not exercise padded rows");
    printf("resized width: %u pixels, stride: %u pixels\n", width, stride);
    await_color(width - 1, height - 1, color, "resized corner", NULL);
}

static void unsupported_type(void)
{
    const char *page[] = {"<title>Other</title><script>document.title='Ran'</script>", "", "text/plain"};
    const uint16_t kinds[] = {WEBWIRE_REQUEST_LOAD_TEXT, WEBWIRE_REQUEST_LOAD_STATIC};
    for (int i = 0; i < 2; i++) {
        expected_unsupported = 20 + i;
        ask(kinds[i], expected_unsupported, NULL, 0, page, 3);
        if (next_report() != WEBWIRE_REPORT_UNSUPPORTED)
            fail("expected unsupported content type");
        expected_unsupported = 0;
        if (strcmp(script("document.title"), "\"New\"") || script_failed)
            fail("unsupported type replaced the document");
        printf("text/plain: request %u unsupported, title %s\n", kinds[i], result);
    }
}

static void static_page(void)
{
    const char *page[] = {
        "<title>Static</title><style>body{background:#008080}"
        "@media (min-width: 300px){body{background:#800080}}</style><body>"
        "<script>document.title='Ran'</script>", "", "text/html"};
    ask(WEBWIRE_REQUEST_LOAD_STATIC, 0, NULL, 0, page, 3);
    await_color(10, 90, 0xff008080, "static picture", NULL);
    script("document.title = 'Changed'");
    if (!script_failed || strcmp(title, "Static"))
        fail("scripts on a static page");
    printf("static: %s, %s\n", title, result);

    resize_page(301, 121, 0xff800080);
    script("document.title");
    if (!script_failed || strcmp(title, "Static"))
        fail("scripts after static resize");
    printf("static resized: %s, %s\n", title, result);

    ask(WEBWIRE_REQUEST_LOAD_TEXT, 0, NULL, 0, page, 3);
    if (strcmp(script("document.title"), "\"Ran\"") || script_failed)
        fail("script on the next page");
    printf("scripted: %s\n", result);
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
    int other_user = argc == 3 && !strcmp(argv[2], "--expect-denied");
    if (other_user && (setuid(1000) || getuid() != 1000 || geteuid() != 1000))
        fail("change client uid");
    /* The service may still be starting. */
    for (int i = 0;; i++) {
        peer = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
        if (peer < 0)
            fail("socket");
        if (connect(peer, (struct sockaddr *)&address, length) == 0) {
            if (other_user)
                fail("unexpected connection from another user");
            break;
        }
        if (other_user && errno == EACCES) {
            close(peer);
            puts("WEBVIEW_DENIED uid=1000 euid=1000 EACCES");
            return 0;
        }
        if (i == 100)
            fail("connect");
        close(peer);
        usleep(50000);
    }
    ask(WEBWIRE_REQUEST_HELLO, 0, (uint32_t[]){WEBWIRE_VERSION}, 1, NULL, 0);
    if (next() != WEBWIRE_REPORT_WELCOME)
        fail("welcome");
    ask(WEBWIRE_REQUEST_OPEN, 0, (uint32_t[]){width, height, 1000, 0xffffffff}, 4, NULL, 0);
    ask(WEBWIRE_REQUEST_LOAD_TEXT, 0, NULL, 0, page, 3);
    await_color(10, 5, 0xffff0000, "first picture", NULL);
    printf("since the start: %.1f ms\n", now() - start);
    if (strcmp(title, "Page of a program"))
        fail(title);

    for (uint32_t action = 0; action < 3; action++)
        ask(WEBWIRE_REQUEST_POINTER, 0, (uint32_t[]){action, 0, 20000, 20000, 1000}, 5, NULL, 0);
    await_color(10, 5, 0xff00ff00, "click", argc > 2 ? argv[2] : NULL);
    if (strcmp(script("[document.querySelector('button').textContent, location.href, 6 * 7]"),
               "[\"Pressed\",\"https://example.test/app/\",42]"))
        fail(result);
    printf("script: %s\n", result);
    script("document.body.style.background = '#0000ff'");
    ask(WEBWIRE_REQUEST_SCROLL, 0, (uint32_t[]){0, 100, 1}, 3, NULL, 0);
    await_color(10, 5, 0xff0000ff, "scroll", NULL);
    if (scroll_y != 100 || content_height != 1200)
        fail("place of the page");
    resize_page(417, 317, 0xff0000ff);
    if (strcmp(script("document.querySelector('button').textContent"), "\"Pressed\""))
        fail("resize lost the document");
    reopen();
    unsupported_type();
    static_page();
    ask(WEBWIRE_REQUEST_WATCH_NAVIGATION, 30, (uint32_t[]){1}, 1, NULL, 0);
    script("location.replace('https://example.test/next')");
    if (script_failed)
        fail("navigation script");
    while (!destination[0])
        next_report();
    if (strcmp(destination, "https://example.test/next") || replace != 1 ||
        strcmp(script("document.title"), "\"Ran\""))
        fail("navigation proposal");
    printf("navigation: %s replace=%u title=%s\n", destination, replace, result);
    const char *offline[] = {
        "<title>Waiting</title><script>fetch('item').then(() => document.title='Loaded',"
        "() => document.title='Offline')</script>", "https://example.test/", "text/html"};
    ask(WEBWIRE_REQUEST_LOAD_TEXT, 0, NULL, 0, offline, 3);
    if (strcmp(script("document.title"), "\"Offline\"") || script_failed)
        fail("fetch without a broker");
    printf("offline: %s\n", result);
    printf("WEBVIEW_OK uid=%u euid=%u\n", (unsigned)getuid(), (unsigned)geteuid());
    return 0;
}
