// SPDX-License-Identifier: MIT
// Temporary _Property table of a session database. Each execution takes a
// snapshot with the same precedence as MsiGetPropertyW. Records own copies,
// so later property changes and executions never alter a fetched row.
//
// Directory targets that only follow from the Directory table are omitted.
// They are not session input, and callers forward this table to another
// installation as a command line. Explicitly selected targets are included.
static int property_query_field(const Unit **q, unsigned *index) {
    Unit name[64];
    if (!identifier(q, name))
        return 0;
    if (**q == '.') {
        ++*q;
        if (compare(name, L"_Property") || !identifier(q, name))
            return 0;
    }
    *index = !compare(name, L"Value");
    return *index || !compare(name, L"Property");
}

static int prepare_properties(struct View *v, const Unit *q) {
    if (!keyword(&q, "SELECT"))
        return 0;
    spaces(&q);
    unsigned count = 0, projection[2] = {0, 1};
    if (*q == '*') {
        ++q;
        count = 2;
    } else
        for (;; ++q) {
            if (count == 2 || !property_query_field(&q, &projection[count++]))
                return 0;
            if (*q != ',')
                break;
        }
    Unit table[64];
    if (!keyword(&q, "FROM") || !identifier(&q, table) || compare(table, L"_Property"))
        return 0;
    if (*q) {
        unsigned column;
        if (!keyword(&q, "WHERE") || !property_query_field(&q, &column) || !predicate(&q, &v->terms[0], 1) || *q ||
            v->terms[0].compare != EQUAL)
            return 0;
        v->terms[0].column = column;
        v->conditions = 1;
    }
    v->live = 1;
    v->fields = count;
    v->projection[0] = projection[0];
    v->projection[1] = projection[1];
    return 1;
}

static unsigned unit_count(const Unit *text) {
    unsigned n = 0;
    while (text[n])
        ++n;
    return n;
}

struct PropertyRows {
    struct Override *head, **tail;
    const Unit *filter;
    unsigned column, units;
};

// Empty properties do not exist and therefore have no row.
static unsigned live_property(struct PropertyRows *rows, const Unit *name, const Unit *value) {
    if (!*value)
        return 0;
    if (rows->filter) {
        const Unit *a = rows->column ? value : name, *b = rows->filter;
        while (*a && *a == *b)
            ++a, ++b;
        if (*a != *b)
            return 0;
    }
    unsigned key = unit_count(name) + 1, units = key + unit_count(value) + 1;
    if (units > LIMIT || rows->units > LIMIT - units)
        return NO_MEMORY;
    struct Override *row = allocate(sizeof(*row) + units * sizeof(Unit));
    if (!row)
        return NO_MEMORY;
    row->next = NULL;
    row->units = units;
    for (unsigned i = 0; i < key; ++i)
        row->text[i] = name[i];
    for (unsigned i = key; i < units; ++i)
        row->text[i] = value[i - key];
    *rows->tail = row;
    rows->tail = &row->next;
    rows->units += units;
    return 0;
}

static const Unit *override_value(const struct Override *p) {
    return p->text + unit_count(p->text) + 1;
}

static int fixed_property(const Unit *name) {
    return same_property(name, L"AdminUser") || same_property(name, L"Privileged");
}

static unsigned package_text(const struct Database *db, unsigned id, Unit **out) {
    *out = NULL;
    if (id >= db->pool.n / 4)
        return OPEN_FAILED;
    unsigned n = db->offsets[id + 1] - db->offsets[id];
    Unit *text = allocate((n + 1) * sizeof(Unit));
    if (!text)
        return NO_MEMORY;
    if (n && MultiByteToWideChar(db->codepage, 0, (const char *)db->data.p + db->offsets[id],
                                 n, text, n) <= 0) {
        discard(text);
        return 1627;
    }
    *out = text;
    return 0;
}

// The slot lock is held for the complete snapshot.
static unsigned execute_properties(struct Slot *s, const Unit *filter) {
    struct View *v = s->view;
    struct PropertyMap *props = s->session->props;
    struct PropertyRows rows = {NULL, NULL, filter, v->conditions && v->terms[0].column == 1, 0};
    rows.tail = &rows.head;
    unsigned status = 0;
    if (session_admin()) {
        status = live_property(&rows, L"AdminUser", L"1");
        if (!status)
            status = live_property(&rows, L"Privileged", L"1");
    }
    for (struct Override *p = props->changes; p && !status; p = p->next)
        if (*p->text != ROW_MARK && !fixed_property(p->text))
            status = live_property(&rows, p->text, override_value(p));
    if (!status && props->source_file && !*find_change(s->session, L"OriginalDatabase"))
        status = live_property(&rows, L"OriginalDatabase", props->source_file);
    static const Unit *const more[] = {L"WindowsVolume", L"VersionNT", L"VersionNT64", L"Msix64", L"MsiAMD64"};
    unsigned folders = sizeof property_folders / sizeof property_folders[0];
    unsigned others = sizeof more / sizeof more[0];
    Unit directory[260];
    for (unsigned i = 0; i < folders + others && !status; ++i) {
        const Unit *name = i < folders ? property_folders[i].name : more[i - folders];
        if (*find_change(s->session, name))
            continue;
        struct Override *target = *find_override(&props->directories, name);
        const Unit *value = target ? override_value(target) : standard_property(name, directory);
        if (value)
            status = live_property(&rows, name, value);
    }
    const struct Stream *table = &props->defaults;
    for (unsigned i = 0; i < table->n / 2 && !status; i += 2) {
        Unit *name = NULL, *value = NULL;
        status = package_text(s->db, u16(table->p + i), &name);
        if (!status && *name && !fixed_property(name) && !*find_change(s->session, name) &&
            !(props->source_file && same_property(name, L"OriginalDatabase")) &&
            !standard_property(name, directory)) {
            struct Override *target = *find_override(&props->directories, name);
            if (target)
                status = live_property(&rows, name, override_value(target));
            else {
                status = package_text(s->db, u16(table->p + table->n / 2 + i), &value);
                if (!status)
                    status = live_property(&rows, name, value);
            }
        }
        discard(value);
        discard(name);
    }
    if (status) {
        free_overrides(rows.head);
        return status;
    }
    free_overrides(v->properties);
    v->properties = v->next_property = rows.head;
    return 0;
}

static unsigned fetch_property(struct Slot *s, unsigned *out) {
    struct View *v = s->view;
    struct Override *row = v->next_property;
    if (!row)
        return NO_MORE;
    struct RecordField *fields = allocate((v->fields + 1) * sizeof(*fields));
    if (!fields)
        return NO_MEMORY;
    fields[0].number = INT32_MIN;
    unsigned handle = 0;
    for (unsigned i = 0; i < v->fields; ++i) {
        const Unit *text = v->projection[i] ? override_value(row) : row->text;
        unsigned n = unit_count(text) + 1;
        Unit *copy = allocate(n * sizeof(Unit));
        if (!copy)
            goto fail;
        for (unsigned j = 0; j < n; ++j)
            copy[j] = text[j];
        fields[i + 1].text = copy;
        fields[i + 1].number = INT32_MIN;
        fields[i + 1].changed = 1;
    }
    handle = add_slot(RECORD, NULL, NULL, 0);
    if (!handle)
        goto fail;
    slots[handle % SLOTS].count = v->fields;
    slots[handle % SLOTS].fields = fields;
    v->next_property = row->next;
    *out = handle;
    return 0;
fail:
    for (unsigned i = 1; i <= v->fields; ++i)
        discard(fields[i].text);
    discard(fields);
    return NO_MEMORY;
}
