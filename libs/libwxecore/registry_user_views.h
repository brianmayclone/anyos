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
    unsigned marker = *n + 1, disposition;
    int err = component(key->path, n, &cursor, 0);
    if (err || fast) return err;
    return key_component(key, marker, node, create, &disposition);
}
