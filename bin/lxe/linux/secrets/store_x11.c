// SPDX-License-Identifier: MIT
// The private display of a Linux program is its only way to lxegui, so the
// keyring is an extension of it. See bin/lxegui/src/x11/keyring.rs.
#define _DEFAULT_SOURCE
#include "store.h"
#include <stdlib.h>
#include <string.h>
#include <xcb/xcb.h>
#include <xcb/xcbext.h>

enum { LIST, READ, WRITE, REMOVE };

static xcb_extension_t keyring = {"ANYOS-KEYRING", 0};
static xcb_connection_t *x;

struct answer {
    uint8_t kind, ok;
    uint16_t sequence;
    uint32_t words, value, len, unused[4];
};

static struct answer *ask(uint8_t minor, uint32_t id, const void *data, uint32_t len) {
    static const char zero[4];
    uint32_t head[3] = {0, id, len};
    const xcb_protocol_request_t request = {3, &keyring, minor, 0};
    // XCB uses the two entries before the first one itself.
    struct iovec parts[5] = {[2] = {head, sizeof head}, [3] = {(void *)data, len}, [4] = {(void *)zero, -len & 3}};
    unsigned sequence = xcb_send_request(x, XCB_REQUEST_CHECKED, parts + 2, &request);
    xcb_generic_error_t *error = NULL;
    struct answer *answer = xcb_wait_for_reply(x, sequence, &error);
    free(error);
    if (answer && (!answer->ok || answer->len > answer->words * 4)) {
        free(answer);
        return NULL;
    }
    return answer;
}

int store_open(void) {
    // Not kept open: lxegui waits for the connections of a program to close.
    x = xcb_connect(NULL, NULL);
    if (x && !xcb_connection_has_error(x)) {
        const xcb_query_extension_reply_t *found = xcb_get_extension_data(x, &keyring);
        if (found && found->present) return 0;
    }
    store_close();
    return -1;
}

void store_close(void) {
    if (x) xcb_disconnect(x);
    x = NULL;
}

int store_list(uint32_t **ids) {
    struct answer *answer = ask(LIST, 0, NULL, 0);
    if (!answer) return -1;
    int count = answer->len / 4;
    *ids = malloc(answer->len + 1);
    if (*ids) memcpy(*ids, answer + 1, answer->len);
    else count = -1;
    free(answer);
    return count;
}

void *store_read(uint32_t id, size_t *len) {
    struct answer *answer = ask(READ, id, NULL, 0);
    if (!answer) return NULL;
    void *data = malloc(answer->len + 1);
    if (data) memcpy(data, answer + 1, answer->len);
    *len = answer->len;
    explicit_bzero(answer + 1, answer->len);
    free(answer);
    return data;
}

uint32_t store_write(uint32_t id, const void *data, size_t len) {
    struct answer *answer = ask(WRITE, id, data, len);
    uint32_t written = answer ? answer->value : 0;
    free(answer);
    return written;
}

int store_remove(uint32_t id) {
    struct answer *answer = ask(REMOVE, id, NULL, 0);
    int rc = answer ? 0 : -1;
    free(answer);
    return rc;
}
