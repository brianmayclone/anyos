// SPDX-License-Identifier: MIT
// Ordered tables of ntdll. The caller owns the table and all memory, so both
// structures have the documented layout. An element follows its links.
#include "dispatcher.h"
#ifndef _M_IX86
typedef uint8_t u8;
#endif

typedef void *Pointer; // an exported declarator cannot follow a star
typedef struct Links {
    struct Links *parent, *left, *right;
    signed char balance;
    u8 height; // reserved for the implementation
} Links;

typedef struct Table Table;
typedef int(__stdcall *Compare)(Table *, const void *, const void *);
typedef void *(__stdcall *Allocate)(Table *, u32);
typedef void(__stdcall *Release)(Table *, void *);
struct Table {
    Links root; // its right child is the tree
    void *ordered;
    u32 ordered_index, count, depth;
    Links *restart;
    u32 deletions;
    Compare compare;
    Allocate allocate;
    Release release;
    void *context;
};
_Static_assert(sizeof(Links) == 4 * sizeof(void *), "RTL_BALANCED_LINKS");
_Static_assert(sizeof(Table) == (sizeof(void *) == 8 ? 104 : 56), "RTL_AVL_TABLE");

static void *element(Links *n) {
    return n ? n + 1 : NULL;
}
static unsigned height(const Links *n) {
    return n ? n->height : 0;
}
static void measure(Links *n) {
    unsigned l = height(n->left), r = height(n->right);
    n->height = (u8)((l > r ? l : r) + 1);
    n->balance = (signed char)((int)r - (int)l);
}
static void replace(Links *old, Links *with) {
    Links *p = old->parent;
    if (p->left == old)
        p->left = with;
    else
        p->right = with;
    if (with)
        with->parent = p;
}

// Lift the child on the given side above its parent.
static Links *lift(Links *n, int right) {
    Links *up = right ? n->right : n->left;
    Links *inner = right ? up->left : up->right;
    replace(n, up);
    if (right)
        n->right = inner, up->left = n;
    else
        n->left = inner, up->right = n;
    if (inner)
        inner->parent = n;
    n->parent = up;
    measure(n);
    measure(up);
    return up;
}
static void rebalance(Table *t, Links *n) {
    while (n != &t->root) {
        measure(n);
        if (n->balance > 1) {
            if (n->right->balance < 0)
                lift(n->right, 0);
            n = lift(n, 1);
        } else if (n->balance < -1) {
            if (n->left->balance > 0)
                lift(n->left, 1);
            n = lift(n, 0);
        }
        n = n->parent;
    }
    t->depth = height(t->root.right);
}

// Return the match, or the parent of a new element and its side.
static Links *find(Table *t, const void *key, int *order) {
    Links *n = t->root.right, *at = &t->root;
    *order = 1;
    while (n) {
        at = n;
        *order = t->compare(t, key, element(n)); // 0 less, 1 greater, 2 equal
        if (*order == 0)
            n = n->left;
        else if (*order == 1)
            n = n->right;
        else
            break;
    }
    return at;
}
static Links *neighbour(Table *t, Links *n, int next) {
    Links *child = next ? n->right : n->left;
    if (child) {
        for (n = child; (child = next ? n->left : n->right);)
            n = child;
        return n;
    }
    for (Links *p = n->parent; p != &t->root; n = p, p = p->parent)
        if ((next ? p->left : p->right) == n)
            return p;
    return NULL;
}

void WIN(RtlInitializeGenericTableAvl, 20) RtlInitializeGenericTableAvl(Table *t, Compare compare, Allocate allocate,
                                                                       Release release, void *context) {
    for (unsigned i = 0; i < sizeof *t; ++i)
        ((volatile u8 *)t)[i] = 0;
    t->root.parent = &t->root;
    t->compare = compare;
    t->allocate = allocate;
    t->release = release;
    t->context = context;
}

Pointer WIN(RtlInsertElementGenericTableAvl, 16) RtlInsertElementGenericTableAvl(Table *t, const void *key, u32 size,
                                                                              u8 *created) {
    int order;
    Links *at = find(t, key, &order), *n = NULL;
    if (at != &t->root && order == 2) {
        if (created)
            *created = 0;
        return element(at);
    }
    if (size <= 0xffffffffu - sizeof *n)
        n = t->allocate(t, size + sizeof *n);
    if (created)
        *created = n != NULL;
    if (!n)
        return NULL;
    n->parent = at;
    n->left = n->right = NULL;
    for (u32 i = 0; i < size; ++i)
        ((volatile u8 *)element(n))[i] = ((const u8 *)key)[i];
    if (order)
        at->right = n;
    else
        at->left = n;
    ++t->count;
    t->ordered = NULL;
    t->ordered_index = 0;
    rebalance(t, n);
    return element(n);
}

Pointer WIN(RtlLookupElementGenericTableAvl, 8) RtlLookupElementGenericTableAvl(Table *t, const void *key) {
    int order;
    Links *n = find(t, key, &order);
    return n != &t->root && order == 2 ? element(n) : NULL;
}

int WIN(RtlDeleteElementGenericTableAvl, 8) RtlDeleteElementGenericTableAvl(Table *t, const void *key) {
    int order;
    Links *n = find(t, key, &order);
    if (n == &t->root || order != 2)
        return 0;
    // An enumeration continues behind the removed element.
    if (t->restart == n)
        t->restart = neighbour(t, n, 0);
    Links *start = n->parent;
    if (n->left && n->right) {
        Links *with = neighbour(t, n, 1);
        start = with->parent == n ? with : with->parent;
        replace(with, with->right);
        with->left = n->left;
        with->right = n->right;
        with->left->parent = with;
        if (with->right)
            with->right->parent = with;
        replace(n, with);
    } else {
        replace(n, n->left ? n->left : n->right);
    }
    --t->count;
    ++t->deletions;
    t->ordered = NULL;
    t->ordered_index = 0;
    rebalance(t, start);
    t->release(t, n);
    return 1;
}

Pointer WIN(RtlEnumerateGenericTableWithoutSplayingAvl, 8)
    RtlEnumerateGenericTableWithoutSplayingAvl(Table *t, void **restart) {
    Links *n = *restart;
    if (n)
        n = neighbour(t, n, 1);
    else
        for (n = t->root.right; n && n->left;)
            n = n->left;
    if (n)
        *restart = n;
    return element(n);
}
Pointer WIN(RtlEnumerateGenericTableAvl, 8) RtlEnumerateGenericTableAvl(Table *t, u8 restart) {
    if (restart)
        t->restart = NULL;
    return RtlEnumerateGenericTableWithoutSplayingAvl(t, (void **)&t->restart);
}
u32 WIN(RtlNumberGenericTableElementsAvl, 4) RtlNumberGenericTableElementsAvl(Table *t) {
    return t->count;
}
int WIN(RtlIsGenericTableEmptyAvl, 4) RtlIsGenericTableEmptyAvl(Table *t) {
    return !t->count;
}
