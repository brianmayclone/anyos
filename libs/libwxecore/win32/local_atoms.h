// SPDX-License-Identifier: MIT
// Each PE process maps its own writable data. Local string atoms never
// enter the user-wide table. Direct indexing also keeps deletion cheap.
extern uint16_t wxe_uppercase(uint16_t);
extern void *malloc(size_t);
extern void free(void *);
struct LocalAtom {
    unsigned refs;
    uint16_t next, len, name[];
};
static struct LocalAtom *local_atoms[0x4000];
static uint16_t atom_buckets[1024];
static unsigned atom_next;
static uint8_t atom_busy;
static void atom_enter(void) {
    while (__atomic_test_and_set(&atom_busy, __ATOMIC_ACQUIRE))
        __asm__ volatile("pause");
}
static void atom_leave(void) { __atomic_clear(&atom_busy, __ATOMIC_RELEASE); }

static unsigned atom_bucket(const uint16_t *name, unsigned len) {
    unsigned h = 0;
    for (unsigned i = 0; i < len; ++i)
        h = h * 33 + wxe_uppercase(name[i]);
    return h % 1024;
}
static uint16_t local_atom(const uint16_t *s, int add) {
    if ((uintptr_t)s <= UINT16_MAX)
        return GlobalFindAtomW(s); // integer, never interned
    unsigned n = 0;
    while (n < 256 && s[n]) ++n;
    if (!n || n > 255) {
        SetLastError(87);
        return 0;
    }
    if (*s == '#' && n > 1) {
        unsigned i = 1;
        while (i < n && s[i] >= '0' && s[i] <= '9') ++i;
        if (i == n)
            return GlobalFindAtomW(s);
    }
    unsigned bucket = atom_bucket(s, n);
    atom_enter();
    for (uint16_t id = atom_buckets[bucket]; id; ) {
        struct LocalAtom *entry = local_atoms[id - 0xc000];
        if (entry->len == n) {
            unsigned i = 0;
            while (i < n && wxe_uppercase(entry->name[i]) == wxe_uppercase(s[i])) ++i;
            if (i == n) {
                if (add && entry->refs != UINT32_MAX) ++entry->refs;
                atom_leave();
                return id;
            }
        }
        id = entry->next;
    }
    if (add) {
        for (unsigned i = 0; i < 0x4000; ++i) {
            unsigned index = atom_next++ % 0x4000;
            if (local_atoms[index]) continue;
            struct LocalAtom *entry = malloc(sizeof *entry + n * 2);
            if (!entry) break;
            entry->len = n;
            entry->refs = 1;
            entry->next = atom_buckets[bucket];
            for (unsigned j = 0; j < n; ++j) entry->name[j] = s[j];
            local_atoms[index] = entry;
            atom_buckets[bucket] = index + 0xc000;
            atom_leave();
            return index + 0xc000;
        }
    }
    atom_leave();
    SetLastError(add ? 8 : 2);
    return 0;
}
static uint16_t local_ansi(const char *s, int add) {
    uint16_t wide[256];
    if ((uintptr_t)s <= UINT16_MAX) return local_atom((const uint16_t *)s, add);
    return MultiByteToWideChar(0, 0, s, -1, wide, 256) ? local_atom(wide, add) : 0;
}
uint16_t ATOM_API(AddAtomW, 4) AddAtomW(const uint16_t *s) { return local_atom(s, 1); }
uint16_t ATOM_API(FindAtomW, 4) FindAtomW(const uint16_t *s) { return local_atom(s, 0); }
uint16_t ATOM_API(AddAtomA, 4) AddAtomA(const char *s) { return local_ansi(s, 1); }
uint16_t ATOM_API(FindAtomA, 4) FindAtomA(const char *s) { return local_ansi(s, 0); }
uint16_t ATOM_API(DeleteAtom, 4) DeleteAtom(uint16_t id) {
    if (id < 0xc000) return 0;
    atom_enter();
    struct LocalAtom *entry = local_atoms[id - 0xc000];
    if (!entry) {
        atom_leave();
        SetLastError(6);
        return id;
    }
    if (!--entry->refs) {
        uint16_t *link = &atom_buckets[atom_bucket(entry->name, entry->len)];
        while (*link != id) link = &local_atoms[*link - 0xc000]->next;
        *link = entry->next;
        local_atoms[id - 0xc000] = NULL;
        free(entry);
    }
    atom_leave();
    return 0;
}
unsigned ATOM_API(GetAtomNameW, 12) GetAtomNameW(uint16_t id, uint16_t *out, int size) {
    if (id < 0xc000) return GlobalGetAtomNameW(id, out, size);
    if (!out || size <= 0) {
        SetLastError(87);
        return 0;
    }
    atom_enter();
    struct LocalAtom *entry = local_atoms[id - 0xc000];
    if (!entry) {
        atom_leave();
        SetLastError(6);
        return 0;
    }
    int n = entry->len < size ? entry->len : size - 1;
    for (int i = 0; i < n; ++i) out[i] = entry->name[i];
    out[n] = 0;
    atom_leave();
    return n;
}
