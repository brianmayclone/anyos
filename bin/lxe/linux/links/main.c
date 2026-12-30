// SPDX-License-Identifier: MIT
// Stands before the xdg-open of Debian: web pages go to the browser that the
// user chose in anyOS, other URLs to the original. The private display
// of the program carries web addresses, see bin/lxegui/src/x11/links.rs.
#define _DEFAULT_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <strings.h>
#include <sys/stat.h>
#include <unistd.h>
#include <xcb/xcb.h>
#include <xcb/xcbext.h>

#define ORIGINAL "/usr/bin/xdg-open"

static xcb_extension_t links = {"ANYOS-LINKS", 0};

struct answer {
    uint8_t kind, ok;
    uint16_t sequence;
    uint32_t words, unused[6];
};

static int ask(xcb_connection_t *x, const char *address) {
    static const char zero[4];
    const xcb_query_extension_reply_t *found = xcb_get_extension_data(x, &links);
    if (!found || !found->present) return 0;
    uint32_t len = strlen(address), head[2] = {0, len};
    const xcb_protocol_request_t request = {3, &links, 0, 0};
    // XCB uses the two entries before the first one itself.
    struct iovec parts[5] = {[2] = {head, sizeof head}, [3] = {(void *)address, len}, [4] = {(void *)zero, -len & 3}};
    unsigned sequence = xcb_send_request(x, XCB_REQUEST_CHECKED, parts + 2, &request);
    xcb_generic_error_t *error = NULL;
    struct answer *answer = xcb_wait_for_reply(x, sequence, &error);
    int ok = answer && answer->ok;
    free(error);
    free(answer);
    return ok;
}

// GIO supplies a single local filename via %f. aos translates the working
// directory (including shared user folders) and asks for native permission.
// Never pass a Linux absolute path as a native path or interpret a command line.
static int installer(char *path) {
    if (*path != '/') return 2;
    for (const unsigned char *p = (unsigned char *)path; *p; ++p)
        if (*p < 32 || *p == 127) return 2;
    char *slash = strrchr(path, '/');
    const char *suffix = strrchr(slash, '.');
    if (!suffix || (strcasecmp(suffix, ".exe") && strcasecmp(suffix, ".msi")
                    && strcasecmp(suffix, ".deb"))) return 2;
    struct stat st;
    if (lstat(path, &st) || !S_ISREG(st.st_mode)) return 2;
    char name[258];
    if (snprintf(name, sizeof name, "./%s", slash + 1) >= (int)sizeof name) return 2;
    *slash = 0;
    if (chdir(*path ? path : "/")) return 2;
    char *const args[] = {"/usr/local/bin/aos", "/System/bin/open", name, NULL};
    execv(args[0], args);
    return 3;
}

int main(int argc, char **argv) {
    if (argc > 1 && !strcmp(argv[1], "--installer"))
        return argc == 3 ? installer(argv[2]) : 2;
    const char *address = argc == 2 ? argv[1] : "";
    if (strncasecmp(address, "http://", 7) && strncasecmp(address, "https://", 8)) {
        execv(ORIGINAL, argv);
        fputs("xdg-open: install xdg-utils to open this\n", stderr);
        return 3;
    }
    xcb_connection_t *x = strlen(address) <= 3000 ? xcb_connect(NULL, NULL) : NULL;
    int ok = x && !xcb_connection_has_error(x) && ask(x, address);
    if (x) xcb_disconnect(x);
    if (!ok) fputs("xdg-open: anyOS did not open the page\n", stderr);
    return ok ? 0 : 4;
}
