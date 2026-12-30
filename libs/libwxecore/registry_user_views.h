// SPDX-License-Identifier: MIT
// HKCU has one hive per UID. Only the architecture-specific class branches
// acquire a Wow6432Node parent. Keep the common parent and ProgIDs shared.
#include "user_class_branch.h"

// At this point the account prefix has already been resolved. Walk the
// implicit key through the same component and storage checks as an explicit
// Wow6432Node. Do not consume the requested component.
static int user_class_parent(Key *key, unsigned *n, const Unit *part, int create, int fast) {
    if (key->root != USER || key->view != VIEW_32 || in_app(key->path)
        || !equal(key->path + ROOT_UNITS + 18, L"\\KSOFTWARE\\KCLASSES")
        || !user_class_branch(part))
        return 0;
    const Unit *node = L"Wow6432Node", *cursor = node;
    key->redirected_class = 1;
    unsigned marker = *n + 1, disposition;
    int err = component(key->path, n, &cursor, 0);
    if (err || fast) return err;
    return key_component(key, marker, node, create, &disposition);
}

// Reopen relative to the same user's Classes hive in the requested view.
// The caller holds a local copy, so the parent handle keeps its own view.
static int switch_user_class(Key *key, unsigned view, int create) {
    if (key->root != USER || key->package || in_app(key->path))
        return 0;
    static const Unit classes[] = L"\\KSOFTWARE\\KCLASSES\\", wow[] = L"KWOW6432NODE\\";
    if (key->temporary && key->redirected_class) return UNSUPPORTED;
    Unit *s = key->path + ROOT_UNITS + 18;
    for (const Unit *p = classes; *p; ++p)
        if (*s++ != *p) return 0;
    Unit *branch = s;
    if (key->view == VIEW_32)
        for (const Unit *p = wow; *p; ++p)
            if (*branch++ != *p) return 0;
    if (key->view == VIEW_32 && !key->redirected_class) return 0;
    if (*branch != 'K' && *branch != 'T') return 0;
    // Use the unescaped component for names such as Media Type.
    Unit logical[MAX_PATH_UNITS + 64];
    full_name(key, logical);
    const Unit *part = logical;
    for (int skip = key->view == VIEW_32 ? 7 : 6; skip; ++part) {
        if (!*part) return 0;
        if (*part == '\\') --skip;
    }
    if (!user_class_branch(part)) return 0;
    // A volatile branch has no corresponding persistent path to rewrite.
    if (key->temporary) return UNSUPPORTED;
    key->redirected_class = view == VIEW_32;
    if (view == VIEW_64) {
        while ((*s++ = *branch++)) {}
    } else {
        unsigned n = 0, extra = sizeof wow / sizeof(Unit) - 1;
        while (s[n]) ++n;
        if ((unsigned)(s - key->path) + n + extra >= MAX_PATH_UNITS) return TOO_LONG;
        for (unsigned i = n + 1; i; --i) s[i - 1 + extra] = s[i - 1];
        copy(s, wow, extra * sizeof(Unit));
    }
    if (!create) return 0;
    unsigned n = 0;
    while (key->path[n]) ++n;
    int err = mirror_parents(key->path, n);
    return err ? err : directory(key->path);
}
