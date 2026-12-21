// Build with cc -static linux_x11_cursor.c -lxcb -lXau -lXdmcp.
// Run on Xvfb and with lxe gui --user in the guest.
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <xcb/xcbext.h>

// Use XCB directly so the guest does not need an XFixes client library.
static xcb_extension_t fixes = {"XFIXES", 0};
static xcb_connection_t *c;

static uint32_t *request(uint8_t minor, uint32_t id, const char *name, int expected_error) {
    uint32_t raw[12] = {0, id};
    size_t len = minor == 24 ? 8 : 12;
    if (name) {
        size_t size = strlen(name);
        assert(size <= sizeof raw - 12);
        raw[2] = size;
        memcpy(raw + 3, name, size);
        len += (size + 3) & ~(size_t)3;
    }
    const xcb_protocol_request_t req = {1, &fixes, minor, minor == 23};
    struct iovec vec[3] = { [2] = {raw, len} };
    unsigned seq = xcb_send_request(c, XCB_REQUEST_CHECKED, vec + 2, &req);
    xcb_generic_error_t *error = NULL;
    uint32_t *reply = NULL;
    if (req.isvoid)
        error = xcb_request_check(c, (xcb_void_cookie_t){seq});
    else
        reply = xcb_wait_for_reply(c, seq, &error);
    if (error) printf("error %u minor %u value %u\n", error->error_code, error->minor_code, error->resource_id);
    assert((error ? error->error_code : 0) == expected_error);
    if (error) assert(error->minor_code == minor && error->resource_id == id);
    free(error);
    return reply;
}

int main(void) {
    setbuf(stdout, NULL);
    c = xcb_connect(NULL, NULL);
    assert(!xcb_connection_has_error(c));
    uint32_t *v = request(0, 5, NULL, 0);
    assert(v && v[2] >= 2);
    free(v);
    uint32_t font = xcb_generate_id(c), cursor = xcb_generate_id(c);
    xcb_open_font(c, font, 6, "cursor");
    xcb_create_glyph_cursor(c, cursor, font, font, 68, 69, 0, 0, 0, 65535, 65535, 65535);
    xcb_close_font(c, font);
    const char *names[] = {NULL, "pointer", "left_ptr", ""};
    for (unsigned i = 0; i < 4; ++i) {
        const char *name = names[i];
        if (name) request(23, cursor, name, 0);
        uint32_t *r = request(24, cursor, NULL, 0);
        assert(r);
        printf("name %u atom %u bytes %u\n", i, r[2], (uint16_t)r[3]);
        if (name) {
            size_t n = strlen(name);
            xcb_intern_atom_reply_t *a = xcb_intern_atom_reply(c, xcb_intern_atom(c, 1, n, name), NULL);
            assert(a && a->atom == r[2]);
            free(a);
            assert((uint16_t)r[3] == n && r[1] == (n+3)/4 && !memcmp(r+8, name, n));
        } else assert(!r[2] && !(uint16_t)r[3]);
        free(r);
    }
    xcb_free_cursor(c, cursor);
    request(23, cursor, "gone", XCB_CURSOR);
    request(24, cursor, NULL, XCB_CURSOR);
    xcb_disconnect(c);
    puts("PASS XFixes cursor names");
}
