// SPDX-License-Identifier: MIT
// One entry of a registry value that is a list with semicolons, such as the
// search path. Other programs change the same value, so only this entry is
// added or taken out, and everything else stays as it is.
#pragma once

// APPEND and PREPEND of msi/environment.rs
enum { LIST_APPEND = 0x102, LIST_PREPEND = 0x202 };

// The place of the entry, or -1.
static int list_find(const Unit *list, unsigned count, const Unit *entry, unsigned units) {
    for (unsigned at = 0; at <= count;) {
        unsigned end = at;
        while (end < count && list[end] != ';')
            ++end;
        unsigned i = 0;
        while (end - at == units && i < units && upper(list[at + i]) == upper(entry[i]))
            ++i;
        if (end - at == units && i == units)
            return (int)at;
        at = end + 1;
    }
    return -1;
}

// "list" holds the value and has room for "room" units. The entry ends with a
// zero. Several products can name the same entry. As for whole values, only
// the last one that is removed takes it out.
static unsigned list_change(uintptr_t root, unsigned view, uintptr_t key, const Unit *path, const Unit *name,
                            Unit *list, unsigned room, const Unit *entry, unsigned units, int prepend, int remove) {
    Unit claim[480];
    unsigned n = 0, type = 2, bytes = (room - 1) * 2;
    while (name[n] && n < 60) {
        claim[n] = name[n];
        ++n;
    }
    if (!units || entry[units] || n + units + 2 > 480)
        return 87;
    claim[n++] = ';';
    for (unsigned i = 0; i <= units; ++i)
        claim[n + i] = entry[i];

    unsigned status = RegQueryValueExW(key, name, NULL, &type, list, &bytes);
    if (status == 2) {
        type = 2;
        bytes = 0;
    } else if (status) {
        return status;
    } else if ((type != 1 && type != 2) || bytes % 2) {
        return 13;
    }
    unsigned count = bytes / 2;
    while (count && !list[count - 1])
        --count;
    int at = list_find(list, count, entry, units);
    if (!remove) {
        if (at >= 0)
            return shared_value(root, view, path, claim, 1, 0) == SHARED_KEEP ? 0 : 183;
        unsigned gap = units + (count != 0);
        if (count + gap + 1 > room)
            return 234;
        if (prepend) {
            for (unsigned i = count; i--;)
                list[i + gap] = list[i];
            if (count)
                list[units] = ';';
        } else if (count) {
            // An empty entry at the end is the place for the new one.
            if (list[count - 1] == ';')
                --gap;
            else
                list[count] = ';';
        }
        unsigned to = prepend ? 0 : count + gap - units;
        for (unsigned i = 0; i < units; ++i) {
            list[to + i] = entry[i];
            if (entry[i] == '%')
                type = 2; // It refers to another variable.
        }
        count += gap;
    } else {
        if (at < 0)
            return 0; // Somebody has removed it already.
        int shared = shared_value(root, view, path, claim, -1, 0);
        if (shared != SHARED_DELETE)
            return shared == SHARED_KEEP ? 0 : 13;
        unsigned from = (unsigned)at + units;
        if (from < count)
            ++from; // with the separator behind it
        else if (at)
            --at; // or with the one before it
        for (unsigned i = from; i < count; ++i)
            list[(unsigned)at + i - from] = list[i];
        count -= from - (unsigned)at;
    }
    if (!count)
        return RegDeleteValueW(key, name);
    list[count] = 0;
    return RegSetValueExW(key, name, 0, type, list, 2 * (count + 1));
}
