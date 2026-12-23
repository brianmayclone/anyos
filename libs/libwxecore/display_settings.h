// SPDX-License-Identifier: MIT
// GDI32 exports DdQueryDisplaySettingsUniqueness as GdiEntry13. The number
// changes whenever the display mode does, so that programs which cache the
// mode can tell without comparing it.
static unsigned display_uniqueness(Rect screen, int frequency) {
    static unsigned long long known;
    static unsigned changes;
    unsigned long long mode = (unsigned)screen.right & 0xffff, old;
    mode |= ((unsigned long long)((unsigned)screen.bottom & 0xffff) << 16) |
            (unsigned long long)((unsigned)frequency & 0x7fffffff) << 32 | 1ull << 63;
    old = __atomic_load_n(&known, __ATOMIC_ACQUIRE);
    if (old != mode && __atomic_compare_exchange_n(&known, &old, mode, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
        __atomic_add_fetch(&changes, 1, __ATOMIC_ACQ_REL);
    return __atomic_load_n(&changes, __ATOMIC_ACQUIRE);
}
