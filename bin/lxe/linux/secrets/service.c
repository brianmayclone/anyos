// SPDX-License-Identifier: MIT
// org.freedesktop.secrets for the private session bus of a Linux program.
// There is one collection, and it is never locked: the anyOS keyring opens
// with the sign-in of the user. Secrets cross the bus in plain form, which
// only this program and its helpers can reach.
#define _DEFAULT_SOURCE
#include "../tray/bus.h"
#include "store.h"
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define ROOT "/org/freedesktop/secrets"
#define LOGIN ROOT "/collection/login"
#define ALIAS ROOT "/aliases/default"
#define SESSION ROOT "/session/1"
#define SERVICE_IF "org.freedesktop.Secret.Service"
#define COLLECTION_IF "org.freedesktop.Secret.Collection"
#define ITEM_IF "org.freedesktop.Secret.Item"
#define SESSION_IF "org.freedesktop.Secret.Session"
#define PROPS "org.freedesktop.DBus.Properties"
#define MAX_ATTRIBUTES 64

struct item {
    uint32_t id;
    uint64_t created, modified;
    char *label, *type;
    void *secret;
    size_t len;
    int count;
    char *key[MAX_ATTRIBUTES], *value[MAX_ATTRIBUTES];
};

static sd_bus *bus;
static struct item **items;
static int used;

// ── Records ──────────────────────────────────────────────────────────

// `lost`: there was no memory for a part, so the record itself may be fine.
struct buffer { unsigned char data[SECRETS_MAX_RECORD]; size_t len; int bad, lost; };

static void put(struct buffer *b, const void *data, size_t len) {
    if (b->bad || len > sizeof b->data - b->len) { b->bad = 1; return; }
    if (len) memcpy(b->data + b->len, data, len);
    b->len += len;
}

static void put_field(struct buffer *b, const void *data, size_t len) {
    uint32_t size = len;
    put(b, &size, sizeof size);
    put(b, data, len);
}

static void get(struct buffer *b, size_t *at, void *out, size_t len) {
    if (b->bad || len > b->len - *at) { b->bad = 1; memset(out, 0, len); return; }
    memcpy(out, b->data + *at, len);
    *at += len;
}

static char *get_field(struct buffer *b, size_t *at, size_t *len) {
    uint32_t size;
    get(b, at, &size, sizeof size);
    if (b->bad || size > b->len - *at) { b->bad = 1; return NULL; }
    char *text = malloc((size_t)size + 1);
    if (!text) { b->bad = b->lost = 1; return NULL; }
    get(b, at, text, size);
    text[size] = 0;
    if (len) *len = size;
    return text;
}

static void clear(struct item *it) {
    if (!it) return;
    if (it->secret) explicit_bzero(it->secret, it->len);
    free(it->secret);
    free(it->label);
    free(it->type);
    for (int i = 0; i < it->count; ++i) { free(it->key[i]); free(it->value[i]); }
    free(it);
}

/// NULL if there is no such record or it is damaged, `failed` if nobody knows.
static struct item *load(uint32_t id, int *failed) {
    static struct buffer b;
    size_t len = 0, at = 0;
    void *data = store_read(id, &len);
    if (!data) {
        *failed = 1;
        return NULL;
    }
    b.len = 0;
    b.bad = b.lost = 0;
    put(&b, data, len);
    explicit_bzero(data, len);
    free(data);
    struct item *it = calloc(1, sizeof *it);
    if (!it) {
        *failed = 1;
        return NULL;
    }
    uint32_t version, count;
    it->id = id;
    get(&b, &at, &version, 4);
    get(&b, &at, &it->created, 8);
    get(&b, &at, &it->modified, 8);
    it->label = get_field(&b, &at, NULL);
    it->type = get_field(&b, &at, NULL);
    it->secret = get_field(&b, &at, &it->len);
    get(&b, &at, &count, 4);
    if (version != 1 || count > MAX_ATTRIBUTES) b.bad = 1;
    for (uint32_t i = 0; !b.bad && i < count; ++i) {
        it->key[i] = get_field(&b, &at, NULL);
        it->value[i] = get_field(&b, &at, NULL);
        it->count = i + 1;
    }
    explicit_bzero(b.data, b.len);
    if (b.bad) {
        *failed |= b.lost;
        clear(it);
        return NULL;
    }
    return it;
}

static int save(struct item *it) {
    static struct buffer b;
    const uint32_t version = 1, count = it->count;
    it->modified = time(NULL);
    if (!it->created) it->created = it->modified;
    b.len = 0;
    b.bad = 0;
    put(&b, &version, 4);
    put(&b, &it->created, 8);
    put(&b, &it->modified, 8);
    put_field(&b, it->label, strlen(it->label));
    put_field(&b, it->type, strlen(it->type));
    put_field(&b, it->secret, it->len);
    put(&b, &count, 4);
    for (int i = 0; i < it->count; ++i) {
        put_field(&b, it->key[i], strlen(it->key[i]));
        put_field(&b, it->value[i], strlen(it->value[i]));
    }
    uint32_t id = b.bad ? 0 : store_write(it->id, b.data, b.len);
    explicit_bzero(b.data, b.len);
    if (!id) return -1;
    it->id = id;
    return 0;
}

/// Another instance of the program may have added or removed records.
static int refresh(void) {
    uint32_t *ids = NULL;
    int count = store_list(&ids);
    if (count < 0) return -1;
    struct item **next = calloc(count + 1, sizeof *next);
    if (!next) { free(ids); return -1; }
    int kept = 0, failed = 0;
    for (int i = 0; i < count; ++i) {
        struct item *it = NULL;
        for (int k = 0; k < used && !it; ++k)
            if (items[k] && items[k]->id == ids[i]) { it = items[k]; items[k] = NULL; }
        if (it || (it = load(ids[i], &failed))) next[kept++] = it;
    }
    for (int k = 0; k < used; ++k) clear(items[k]);
    free(items);
    free(ids);
    items = next;
    used = kept;
    // A program would make a new record for one that it does not find.
    return failed ? -1 : 0;
}

static struct item *find(const char *path) {
    unsigned id;
    char end;
    if (strncmp(path, LOGIN "/", sizeof LOGIN) || sscanf(path + sizeof LOGIN, "%u%c", &id, &end) != 1) return NULL;
    for (int i = 0; i < used; ++i) if (items[i]->id == id) return items[i];
    return NULL;
}

static const char *path_of(const struct item *it) {
    static char path[sizeof LOGIN + 12];
    snprintf(path, sizeof path, LOGIN "/%u", it->id);
    return path;
}

static const char *attribute(const struct item *it, const char *key) {
    for (int i = 0; i < it->count; ++i) if (!strcmp(it->key[i], key)) return it->value[i];
    return NULL;
}

/// Every attribute of the query is in the item. `exact` allows no others.
static int matches(const struct item *it, const struct item *query, int exact) {
    if (exact && it->count != query->count) return 0;
    for (int i = 0; i < query->count; ++i) {
        const char *value = attribute(it, query->key[i]);
        if (!value || strcmp(value, query->value[i])) return 0;
    }
    return 1;
}

// ── Messages ─────────────────────────────────────────────────────────

static int fail(sd_bus_message *m, const char *name, const char *text) {
    return sd_bus_reply_method_errorf(m, name, "%s", text);
}
static int invalid(sd_bus_message *m) { return fail(m, "org.freedesktop.DBus.Error.InvalidArgs", "Invalid arguments"); }
static int missing(sd_bus_message *m) { return fail(m, "org.freedesktop.Secret.Error.NoSuchObject", "No such object"); }
static int refused(sd_bus_message *m) { return fail(m, "org.freedesktop.DBus.Error.Failed", "The anyOS keyring did not store the secret"); }

static int read_attributes(sd_bus_message *m, struct item *it) {
    for (int i = 0; i < it->count; ++i) { free(it->key[i]); free(it->value[i]); }
    it->count = 0;
    if (sd_bus_message_enter_container(m, 'a', "{ss}") < 0) return -1;
    int more;
    while ((more = sd_bus_message_enter_container(m, 'e', "ss")) > 0) {
        const char *key, *value;
        if (it->count == MAX_ATTRIBUTES || sd_bus_message_read(m, "ss", &key, &value) <= 0) return -1;
        it->key[it->count] = strdup(key);
        it->value[it->count] = strdup(value);
        if (!it->key[it->count] || !it->value[it->count++]) return -1;
        if (sd_bus_message_exit_container(m) < 0) return -1;
    }
    return more < 0 ? -1 : sd_bus_message_exit_container(m);
}

static int read_secret(sd_bus_message *m, struct item *it) {
    const char *session, *type;
    const void *parameters, *secret;
    size_t ignored, len;
    if (sd_bus_message_enter_container(m, 'r', "oayays") <= 0 ||
        sd_bus_message_read(m, "o", &session) <= 0 ||
        sd_bus_message_read_array(m, 'y', &parameters, &ignored) < 0 ||
        sd_bus_message_read_array(m, 'y', &secret, &len) < 0 ||
        sd_bus_message_read(m, "s", &type) <= 0 || sd_bus_message_exit_container(m) < 0) return -1;
    char *copy = malloc(len + 1), *kind = strdup(type);
    if (!copy || !kind) { free(copy); free(kind); return -1; }
    if (len) memcpy(copy, secret, len);
    copy[len] = 0;
    if (it->secret) explicit_bzero(it->secret, it->len);
    free(it->secret);
    free(it->type);
    it->secret = copy;
    it->type = kind;
    it->len = len;
    return 0;
}

static int set_label(struct item *it, const char *label) {
    char *copy = strdup(label);
    if (!copy) return -1;
    free(it->label);
    it->label = copy;
    return 0;
}

static void add_secret(sd_bus_message *r, const struct item *it) {
    sd_bus_message_open_container(r, 'r', "oayays");
    sd_bus_message_append(r, "o", SESSION);
    sd_bus_message_append_array(r, 'y', NULL, 0);
    sd_bus_message_append_array(r, 'y', it->secret, it->len);
    sd_bus_message_append(r, "s", *it->type ? it->type : "text/plain");
    sd_bus_message_close_container(r);
}

static void add_paths(sd_bus_message *r, const struct item *query) {
    sd_bus_message_open_container(r, 'a', "o");
    for (int i = 0; i < used; ++i)
        if (!query || matches(items[i], query, 0)) sd_bus_message_append(r, "o", path_of(items[i]));
    sd_bus_message_close_container(r);
}

static int finish(sd_bus_message *r) {
    int rc = sd_bus_send(bus, r, NULL);
    sd_bus_message_unref(r);
    return rc < 0 ? rc : 1;
}

static void announce(const char *signal, const char *path) {
    sd_bus_emit_signal(bus, LOGIN, COLLECTION_IF, signal, "o", path);
}

// ── Properties ───────────────────────────────────────────────────────

/// Appends the value as a variant. Returns 0 for an unknown property.
static int add_property(sd_bus_message *r, const char *interface, const char *name, const struct item *it) {
    if (!strcmp(interface, SERVICE_IF)) {
        if (strcmp(name, "Collections")) return 0;
        sd_bus_message_append(r, "v", "ao", 1, LOGIN);
        return 1;
    }
    const int collection = !strcmp(interface, COLLECTION_IF);
    if (!collection && (strcmp(interface, ITEM_IF) || !it)) return 0;
    if (!strcmp(name, "Locked")) sd_bus_message_append(r, "v", "b", 0);
    else if (!strcmp(name, "Label")) sd_bus_message_append(r, "v", "s", collection ? "Login" : it->label);
    else if (!strcmp(name, "Created")) sd_bus_message_append(r, "v", "t", collection ? (uint64_t)0 : it->created);
    else if (!strcmp(name, "Modified")) sd_bus_message_append(r, "v", "t", collection ? (uint64_t)0 : it->modified);
    else if (collection && !strcmp(name, "Items")) {
        sd_bus_message_open_container(r, 'v', "ao");
        add_paths(r, NULL);
        sd_bus_message_close_container(r);
    } else if (!collection && !strcmp(name, "Type")) {
        const char *schema = attribute(it, "xdg:schema");
        sd_bus_message_append(r, "v", "s", schema ? schema : "org.freedesktop.Secret.Generic");
    } else if (!collection && !strcmp(name, "Attributes")) {
        sd_bus_message_open_container(r, 'v', "a{ss}");
        sd_bus_message_open_container(r, 'a', "{ss}");
        for (int i = 0; i < it->count; ++i) sd_bus_message_append(r, "{ss}", it->key[i], it->value[i]);
        sd_bus_message_close_container(r);
        sd_bus_message_close_container(r);
    } else return 0;
    return 1;
}

static int properties(sd_bus_message *m, const char *path, struct item *it) {
    static const char *names[] = {"Collections", "Items", "Attributes", "Label", "Type", "Locked", "Created", "Modified"};
    const char *interface, *name;
    const char *own = it ? ITEM_IF : strcmp(path, ROOT) ? COLLECTION_IF : SERVICE_IF;
    sd_bus_message *r;
    if (sd_bus_message_is_method_call(m, PROPS, "GetAll")) {
        if (sd_bus_message_read(m, "s", &interface) <= 0) return invalid(m);
        if (*interface && strcmp(interface, own)) return invalid(m);
        if (sd_bus_message_new_method_return(m, &r) < 0) return -1;
        sd_bus_message_open_container(r, 'a', "{sv}");
        for (size_t i = 0; i < sizeof names / sizeof *names; ++i) {
            // The container needs its key first, so ask whether it exists.
            const int all = !strcmp(names[i], "Label") || !strcmp(names[i], "Locked") ||
                            !strcmp(names[i], "Created") || !strcmp(names[i], "Modified");
            const int has = it ? all || i == 2 || i == 4 : strcmp(path, ROOT) ? all || i == 1 : i == 0;
            if (!has) continue;
            sd_bus_message_open_container(r, 'e', "sv");
            sd_bus_message_append(r, "s", names[i]);
            add_property(r, own, names[i], it);
            sd_bus_message_close_container(r);
        }
        sd_bus_message_close_container(r);
        return finish(r);
    }
    if (sd_bus_message_read(m, "ss", &interface, &name) <= 0) return invalid(m);
    if (sd_bus_message_is_method_call(m, PROPS, "Get")) {
        if (sd_bus_message_new_method_return(m, &r) < 0) return -1;
        if (add_property(r, *interface ? interface : own, name, it)) return finish(r);
        sd_bus_message_unref(r);
        return fail(m, "org.freedesktop.DBus.Error.UnknownProperty", "Unknown property");
    }
    if (!sd_bus_message_is_method_call(m, PROPS, "Set")) return 0;
    if (!it) return sd_bus_reply_method_return(m, "");
    const char *label;
    if (!strcmp(name, "Label")) {
        if (sd_bus_message_read(m, "v", "s", &label) <= 0 || set_label(it, label)) return invalid(m);
    } else if (!strcmp(name, "Attributes")) {
        if (sd_bus_message_enter_container(m, 'v', "a{ss}") <= 0 || read_attributes(m, it) < 0) return invalid(m);
    } else return fail(m, "org.freedesktop.DBus.Error.PropertyReadOnly", "Read-only property");
    if (save(it)) return refused(m);
    announce("ItemChanged", path_of(it));
    return sd_bus_reply_method_return(m, "");
}

// ── Methods ──────────────────────────────────────────────────────────

static int search(sd_bus_message *m, int service) {
    struct item query = {0};
    sd_bus_message *r;
    int rc = read_attributes(m, &query);
    if (rc < 0) rc = invalid(m);
    else if ((rc = sd_bus_message_new_method_return(m, &r)) >= 0) {
        add_paths(r, &query);
        if (service) sd_bus_message_append(r, "ao", 0);
        rc = finish(r);
    }
    for (int i = 0; i < query.count; ++i) { free(query.key[i]); free(query.value[i]); }
    return rc;
}

static int create_item(sd_bus_message *m) {
    struct item *it = calloc(1, sizeof *it);
    const char *name, *label;
    int replace = 0, more = -1;
    if (!it || set_label(it, "") || sd_bus_message_enter_container(m, 'a', "{sv}") < 0) goto bad;
    while ((more = sd_bus_message_enter_container(m, 'e', "sv")) > 0) {
        if (sd_bus_message_read(m, "s", &name) <= 0) goto bad;
        if (!strcmp(name, ITEM_IF ".Label")) {
            if (sd_bus_message_read(m, "v", "s", &label) <= 0 || set_label(it, label)) goto bad;
        } else if (!strcmp(name, ITEM_IF ".Attributes")) {
            if (sd_bus_message_enter_container(m, 'v', "a{ss}") <= 0 || read_attributes(m, it) < 0 ||
                sd_bus_message_exit_container(m) < 0) goto bad;
        } else if (sd_bus_message_skip(m, "v") < 0) goto bad;
        if (sd_bus_message_exit_container(m) < 0) goto bad;
    }
    if (more < 0 || sd_bus_message_exit_container(m) < 0 || read_secret(m, it) ||
        sd_bus_message_read(m, "b", &replace) <= 0) goto bad;
    int at = used;
    for (int i = 0; replace && i < used; ++i) if (matches(items[i], it, 1)) { at = i; break; }
    if (at < used) {
        it->id = items[at]->id;
        it->created = items[at]->created;
    }
    struct item **grown = at < used ? items : realloc(items, (used + 1) * sizeof *items);
    if (grown) items = grown;
    if (!grown || save(it)) { clear(it); return refused(m); }
    const int fresh = at == used;
    if (fresh) ++used;
    else clear(items[at]);
    items[at] = it;
    announce(fresh ? "ItemCreated" : "ItemChanged", path_of(it));
    return sd_bus_reply_method_return(m, "oo", path_of(it), "/");
bad:
    clear(it);
    return invalid(m);
}

static int get_secrets(sd_bus_message *m) {
    sd_bus_message *r;
    const char *path;
    if (sd_bus_message_new_method_return(m, &r) < 0) return -1;
    sd_bus_message_open_container(r, 'a', "{o(oayays)}");
    if (sd_bus_message_enter_container(m, 'a', "o") < 0) { sd_bus_message_unref(r); return invalid(m); }
    while (sd_bus_message_read(m, "o", &path) > 0) {
        struct item *it = find(path);
        if (!it) continue;
        sd_bus_message_open_container(r, 'e', "o(oayays)");
        sd_bus_message_append(r, "o", path);
        add_secret(r, it);
        sd_bus_message_close_container(r);
    }
    sd_bus_message_close_container(r);
    return finish(r);
}

/// Nothing is ever locked. Report what the caller named as unlocked.
static int unlock(sd_bus_message *m) {
    sd_bus_message *r;
    const char *path;
    if (sd_bus_message_new_method_return(m, &r) < 0) return -1;
    sd_bus_message_open_container(r, 'a', "o");
    if (sd_bus_message_enter_container(m, 'a', "o") < 0) { sd_bus_message_unref(r); return invalid(m); }
    while (sd_bus_message_read(m, "o", &path) > 0)
        if (find(path) || !strcmp(path, LOGIN) || !strcmp(path, ALIAS)) sd_bus_message_append(r, "o", path);
    sd_bus_message_close_container(r);
    sd_bus_message_append(r, "o", "/");
    return finish(r);
}

static int service(sd_bus_message *m) {
    const char *name, *path;
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "OpenSession")) {
        if (sd_bus_message_read(m, "s", &name) <= 0) return invalid(m);
        // libsecret asks for an encrypted session first and then for this one.
        if (strcmp(name, "plain")) return fail(m, "org.freedesktop.DBus.Error.NotSupported", "Only plain sessions");
        return sd_bus_reply_method_return(m, "vo", "s", "", SESSION);
    }
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "SearchItems")) return search(m, 1);
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "GetSecrets")) return get_secrets(m);
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "Unlock")) return unlock(m);
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "Lock")) return sd_bus_reply_method_return(m, "aoo", 0, "/");
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "CreateCollection"))
        return sd_bus_reply_method_return(m, "oo", LOGIN, "/");
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "ReadAlias")) {
        if (sd_bus_message_read(m, "s", &name) <= 0) return invalid(m);
        const int known = !strcmp(name, "default") || !strcmp(name, "login");
        return sd_bus_reply_method_return(m, "o", known ? LOGIN : "/");
    }
    if (sd_bus_message_is_method_call(m, SERVICE_IF, "SetAlias")) {
        if (sd_bus_message_read(m, "so", &name, &path) <= 0) return invalid(m);
        return sd_bus_reply_method_return(m, "");
    }
    return 0;
}

static int item(sd_bus_message *m, struct item *it) {
    sd_bus_message *r;
    if (sd_bus_message_is_method_call(m, ITEM_IF, "GetSecret")) {
        if (sd_bus_message_new_method_return(m, &r) < 0) return -1;
        add_secret(r, it);
        return finish(r);
    }
    if (sd_bus_message_is_method_call(m, ITEM_IF, "SetSecret")) {
        if (read_secret(m, it)) return invalid(m);
        if (save(it)) return refused(m);
        announce("ItemChanged", path_of(it));
        return sd_bus_reply_method_return(m, "");
    }
    if (sd_bus_message_is_method_call(m, ITEM_IF, "Delete")) {
        if (store_remove(it->id)) return refused(m);
        announce("ItemDeleted", path_of(it));
        for (int i = 0; i < used; ++i) if (items[i] == it) { items[i] = items[--used]; break; }
        clear(it);
        return sd_bus_reply_method_return(m, "o", "/");
    }
    return 0;
}

static int dispatch(sd_bus_message *m, const char *path) {
    struct item *it = find(path);
    const int collection = !strcmp(path, LOGIN) || !strcmp(path, ALIAS);
    if (!it && !collection && strcmp(path, ROOT)) return missing(m);
    if (sd_bus_message_is_method_call(m, PROPS, NULL)) return properties(m, path, it);
    if (it) return item(m, it);
    if (!collection) return service(m);
    if (sd_bus_message_is_method_call(m, COLLECTION_IF, "SearchItems")) return search(m, 0);
    if (sd_bus_message_is_method_call(m, COLLECTION_IF, "CreateItem")) return create_item(m);
    if (sd_bus_message_is_method_call(m, COLLECTION_IF, "Delete"))
        return fail(m, "org.freedesktop.DBus.Error.NotSupported", "The login collection stays");
    return 0;
}

static int called(sd_bus_message *m, void *data, sd_bus_error *error) {
    (void)data; (void)error;
    const char *path = sd_bus_message_get_path(m);
    if (!path) return 0;
    if (sd_bus_message_is_method_call(m, SESSION_IF, "Close")) return sd_bus_reply_method_return(m, "");
    // Introspection and the like need no keyring.
    if (!sd_bus_message_is_method_call(m, PROPS, NULL) && !sd_bus_message_is_method_call(m, SERVICE_IF, NULL) &&
        !sd_bus_message_is_method_call(m, COLLECTION_IF, NULL) && !sd_bus_message_is_method_call(m, ITEM_IF, NULL))
        return 0;
    if (store_open()) return fail(m, "org.freedesktop.DBus.Error.Failed", "The anyOS keyring is not available");
    int rc = refresh() ? fail(m, "org.freedesktop.DBus.Error.Failed", "The anyOS keyring does not answer") : dispatch(m, path);
    store_close();
    return rc;
}

int main(void) {
    signal(SIGPIPE, SIG_IGN);
    if (sd_bus_open_user(&bus) < 0 || sd_bus_add_fallback(bus, NULL, ROOT, called, NULL) < 0 ||
        sd_bus_request_name(bus, "org.freedesktop.secrets", 0) < 0) return 1;
    for (;;) {
        int more = sd_bus_process(bus, NULL);
        if (more < 0 || (!more && sd_bus_wait(bus, UINT64_MAX) < 0)) return 0;
    }
}
