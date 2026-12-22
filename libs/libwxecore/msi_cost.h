// SPDX-License-Identifier: MIT
// Package-local cost accounting. String pool IDs are shared across the
// Component, Feature and File streams of a decoded database.
struct CostEntry {
    uint64_t bytes;
    unsigned directory, level;
    int feature;
};
struct CostPlan {
    unsigned count, files_ready;
    struct CostEntry entries[];
};

static int cost_column(struct Database *db, struct View *v, unsigned col,
                       const Unit *name, unsigned width, unsigned text) {
    return col < v->fields && v->columns[col].width == width &&
           !!v->columns[col].text == text && matches(db, v->columns[col].name, name);
}

// The slot lock serializes reads of the shared file-backed CFB cursor.
static unsigned cost_metadata(struct Database *db, struct CostPlan *plan, int feature) {
    const Unit *table = feature ? L"Feature" : L"Component";
    if (!action_has_rows(db, table))
        return 0;
    struct View *v = allocate(sizeof(*v));
    if (!v)
        return NO_MEMORY;
    unsigned result = OPEN_FAILED;
    unsigned col = feature ? 5 : 2;
    if (!open_table(db, v, table) || !cost_column(db, v, 0, table, 2, 1) ||
        !cost_column(db, v, col, feature ? L"Level" : L"Directory_", 2, !feature))
        goto done;
    for (unsigned i = 0; i < v->rows; ++i) {
        unsigned id = u16(v->data.p + 2 * i);
        unsigned value = u16(v->data.p + v->columns[col].offset + 2 * i);
        if (!id || id >= plan->count || !value)
            goto done;
        struct CostEntry *entry = &plan->entries[id];
        if (feature) {
            if (entry->feature || value < 0x8000)
                goto done;
            entry->feature = 1;
            entry->level = value ^ 0x8000;
        } else {
            if (entry->directory || value >= plan->count)
                goto done;
            entry->directory = value;
        }
    }
    result = 0;
done:
    free_view(v);
    return result;
}

static unsigned cost_initialize(unsigned handle, struct Database *db, struct Session *state) {
    unsigned count = db->pool.n / 4;
    struct CostPlan *plan = allocate(sizeof(*plan) + count * sizeof(struct CostEntry));
    if (!plan)
        return NO_MEMORY;
    plan->count = count;
    lock_slots();
    unsigned result = cost_metadata(db, plan, 0);
    if (!result)
        result = cost_metadata(db, plan, 1);
    finish(0);
    unsigned size = 0;
    if (!result)
        result = MsiGetPropertyW(handle, L"ROOTDRIVE", NULL, &size);
    if (!result && !size)
        result = MsiSetPropertyW(handle, L"ROOTDRIVE", L"C:\\");
    if (!result)
        result = MsiSetPropertyW(handle, L"CostingComplete", L"0");
    if (result) {
        discard(plan);
        return result;
    }
    lock_slots();
    discard(state->cost);
    state->cost = plan;
    free_overrides(state->directories);
    state->directories = NULL;
    return finish(0);
}

static unsigned file_cost(struct Database *db, struct CostPlan *plan) {
    if (!plan)
        return ACTION_FAILED;
    struct View *v = allocate(sizeof(*v));
    if (!v)
        return NO_MEMORY;
    lock_slots();
    plan->files_ready = 0;
    for (unsigned i = 0; i < plan->count; ++i)
        plan->entries[i].bytes = 0;
    if (action_has_rows(db, L"File")) {
        if (!open_table(db, v, L"File") ||
            !cost_column(db, v, 1, L"Component_", 2, 1) ||
            !cost_column(db, v, 3, L"FileSize", 4, 0))
            goto done;
        for (unsigned i = 0; i < v->rows; ++i) {
            unsigned id = u16(v->data.p + v->columns[1].offset + 2 * i);
            unsigned size = u32(v->data.p + v->columns[3].offset + 4 * i) ^ 0x80000000u;
            if (id >= plan->count || !plan->entries[id].directory || size > 0x7fffffffu)
                goto done;
            plan->entries[id].bytes += size;
        }
    }
    plan->files_ready = 1;
done:
    free_view(v);
    return finish(plan->files_ready ? 0 : OPEN_FAILED);
}
