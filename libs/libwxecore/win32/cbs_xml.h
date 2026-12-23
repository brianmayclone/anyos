// SPDX-License-Identifier: MIT
// Small XML reader for component manifests. The text stays in place, names
// lose their prefix, and only elements and attributes are kept.
typedef struct Attr {
    const char *name, *value;
    struct Attr *next;
} Attr;
typedef struct Node {
    const char *name;
    Attr *attrs;
    const char *text;
    struct Node *child, *last, *next, *parent;
} Node;

static int same(const char *a, const char *b) {
    for (;; ++a, ++b) {
        char x = *a, y = *b;
        if (x >= 'A' && x <= 'Z')
            x += 32;
        if (y >= 'A' && y <= 'Z')
            y += 32;
        if (x != y)
            return 0;
        if (!x)
            return 1;
    }
}
static const char *attr(const Node *n, const char *name) {
    for (const Attr *a = n->attrs; a; a = a->next)
        if (same(a->name, name))
            return a->value;
    return 0;
}
static Node *child(const Node *n, const char *name) {
    for (Node *c = n->child; c; c = c->next)
        if (same(c->name, name))
            return c;
    return 0;
}
static Node *sibling(const Node *n, const char *name) {
    for (Node *c = n->next; c; c = c->next)
        if (same(c->name, name))
            return c;
    return 0;
}

static int blank(char c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; }
static int name_end(char c) { return !c || blank(c) || c == '>' || c == '/' || c == '='; }
static const char *local(char *name) {
    const char *result = name;
    for (; *name; ++name)
        if (*name == ':')
            result = name + 1;
    return result;
}

// Replace entities. The result is never longer than its source.
static int unescape(char *s) {
    char *out = s;
    while (*s) {
        if (*s != '&') {
            *out++ = *s++;
            continue;
        }
        char *end = ++s;
        while (*end && *end != ';' && end - s < 12)
            ++end;
        if (*end != ';')
            return 0;
        *end = 0;
        if (*s == '#') {
            unsigned base = s[1] == 'x' ? 16 : 10, v = 0;
            char *p = s + (base == 16 ? 2 : 1);
            if (!*p)
                return 0;
            for (; *p; ++p) {
                unsigned d = *p >= '0' && *p <= '9' ? *p - '0' : (*p | 32) >= 'a' ? (*p | 32) - 'a' + 10 : 99;
                if (d >= base || (v = v * base + d) > 0x10ffff)
                    return 0;
            }
            if (!v || (v >= 0xd800 && v < 0xe000))
                return 0;
            if (v < 0x80) {
                *out++ = (char)v;
            } else {
                int more = v < 0x800 ? 1 : v < 0x10000 ? 2 : 3;
                *out++ = (char)((0xf00 >> more) | v >> 6 * more);
                while (more--)
                    *out++ = (char)(0x80 | (v >> 6 * more & 63));
            }
        } else if (same(s, "amp")) {
            *out++ = '&';
        } else if (same(s, "lt")) {
            *out++ = '<';
        } else if (same(s, "gt")) {
            *out++ = '>';
        } else if (same(s, "quot")) {
            *out++ = '"';
        } else if (same(s, "apos")) {
            *out++ = '\'';
        } else {
            return 0;
        }
        s = end + 1;
    }
    *out = 0;
    return 1;
}

static char *find(char *s, const char *what) {
    for (; *s; ++s) {
        unsigned i = 0;
        while (what[i] && s[i] == what[i])
            ++i;
        if (!what[i])
            return s;
    }
    return 0;
}

// Parse zero-terminated UTF-8. Returns the root element or 0 for bad input.
static Node *parse(char *s) {
    Node *root = 0, *open = 0;
    if ((unsigned char)s[0] == 0xef && (unsigned char)s[1] == 0xbb && (unsigned char)s[2] == 0xbf)
        s += 3;
    for (;;) {
        char *text = s;
        while (*s && *s != '<')
            ++s;
        if (!*s)
            return open ? 0 : root;
        *s++ = 0;
        if (open && !open->text && !open->child) {
            while (blank(*text))
                ++text;
            if (*text && !unescape(text))
                return 0;
            open->text = text;
        }
        if (*s == '?' || *s == '!') {
            int comment = s[0] == '!' && s[1] == '-' && s[2] == '-';
            // Entity definitions and CDATA do not occur in manifests.
            if (*s == '!' && !comment)
                return 0;
            char *end = find(s, comment ? "-->" : "?>");
            if (!end)
                return 0;
            s = end + (comment ? 3 : 2);
            continue;
        }
        if (*s == '/') {
            char *name = ++s;
            while (!name_end(*s))
                ++s;
            char c = *s;
            *s = 0;
            if (!open || !same(local(name), open->name))
                return 0;
            *s = c;
            while (blank(*s))
                ++s;
            if (*s++ != '>')
                return 0;
            open = open->parent;
            continue;
        }
        Node *n = take(sizeof *n);
        if (!n || (!open && root))
            return 0;
        char *name = s;
        while (!name_end(*s))
            ++s;
        if (s == name)
            return 0;
        char c = *s;
        *s = 0;
        n->name = local(name);
        n->parent = open;
        if (!open)
            root = n;
        else if (open->last)
            open->last->next = n;
        else
            open->child = n;
        if (open)
            open->last = n;
        Attr **tail = &n->attrs;
        for (;;) {
            while (blank(c))
                c = *++s;
            if (c == '>') {
                ++s;
                open = n;
                break;
            }
            if (c == '/') {
                if (s[1] != '>')
                    return 0;
                s += 2;
                break;
            }
            Attr *a = take(sizeof *a);
            if (!a || !c)
                return 0;
            char *key = s;
            while (!name_end(*s))
                ++s;
            char *stop = s;
            while (blank(*s))
                ++s;
            if (stop == key || *s++ != '=')
                return 0;
            while (blank(*s))
                ++s;
            char quote = *s++;
            if (quote != '"' && quote != '\'')
                return 0;
            char *value = s;
            while (*s && *s != quote)
                ++s;
            if (!*s)
                return 0;
            *s = 0;
            *stop = 0;
            if (!unescape(value))
                return 0;
            a->name = local(key);
            a->value = value;
            *tail = a;
            tail = &a->next;
            c = *++s;
        }
    }
}
