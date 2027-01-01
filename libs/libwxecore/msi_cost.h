// SPDX-License-Identifier: MIT
// The cost accounting of a session, see struct CostPlan.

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
    if (feature && !cost_column(db, v, 1, L"Feature_Parent", 2, 1))
        plan->flat_features = 0;
    for (unsigned i = 0; i < v->rows; ++i) {
        unsigned id = u16(v->data.p + 2 * i);
        unsigned value = u16(v->data.p + v->columns[col].offset + 2 * i);
        if (!id || id >= plan->count || !value)
            goto done;
        struct CostEntry *entry = &plan->entries[id];
        if (feature) {
            if (entry->feature || value < 0x8000)
                goto done;
            if (plan->flat_features && u16(v->data.p + v->columns[1].offset + 2 * i))
                plan->flat_features = 0;
            entry->feature = 1;
            entry->level = value ^ 0x8000;
        } else {
            if (entry->directory || value >= plan->count)
                goto done;
            entry->directory = value;
            if (!cost_column(db, v, 4, L"Condition", 2, 1))
                goto done;
            entry->condition = u16(v->data.p + v->columns[4].offset + 2 * i);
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
    plan->flat_features = 1;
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
    free_overrides(state->props->directories);
    state->props->directories = NULL;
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

#include "msi_dirs.h"

// This pass supports default levels and ADDLOCAL=ALL for flat features.
// Leave the transaction planner responsible for validating the install.
// INSTALLSTATE_LOCAL for a component that this session will install.
static int cost_state(unsigned handle, const Unit *name) {
    int state = STATE_UNKNOWN;
    lock_slots();
    struct Slot *s = lookup(handle, SESSION);
    struct CostPlan *plan = s ? s->session->cost : NULL;
    for (unsigned i = 1; plan && plan->finished && i < plan->count; ++i)
        if (plan->entries[i].selected && matches(s->db, i, name))
            state = 3;
    finish(0);
    return state;
}
// A row of the Condition table gives its feature another level while the
// condition is true. The rows have no order, so two of them must agree.
static unsigned feature_conditions(unsigned session, struct Database *package, struct CostPlan *plan) {
    if (!action_has_rows(package, L"Condition"))
        return 0;
    struct View *v = allocate(sizeof(*v));
    if (!v)
        return NO_MEMORY;
    lock_slots();
    unsigned result = open_table(package, v, L"Condition") && cost_column(package, v, 0, L"Feature_", 2, 1) &&
                              cost_column(package, v, 1, L"Level", 2, 0) && cost_column(package, v, 2, L"Condition", 2, 1)
                          ? 0 : OPEN_FAILED;
    finish(0);
    for (unsigned i = 0; !result && i < v->rows; ++i) {
        const unsigned feature = u16(v->data.p + 2 * i);
        const unsigned level = u16(v->data.p + v->columns[1].offset + 2 * i) ^ 0x8000;
        Unit text[256];
        if (feature >= plan->count || !plan->entries[feature].feature || level >= 0x8000 ||
            !dir_text(package, u16(v->data.p + v->columns[2].offset + 2 * i), text, 256)) {
            result = OPEN_FAILED;
            break;
        }
        const int holds = MsiEvaluateConditionW(session, text);
        struct CostEntry *e = &plan->entries[feature];
        if (holds != 0 && holds != 1)
            result = NOT_SUPPORTED;
        else if (holds && e->conditioned && e->costed_level != level)
            result = NOT_SUPPORTED;
        else if (holds)
            e->costed_level = level, e->conditioned = 1;
    }
    free_view(v);
    return result;
}
static unsigned cost_finalize(unsigned session, unsigned db, struct Database *package,
                              struct CostPlan *plan) {
    if (!plan || !plan->files_ready)
        return ACTION_FAILED;
    Unit local[4];
    unsigned length = 4;
    unsigned result = MsiGetPropertyW(session, L"ADDLOCAL", local, &length);
    if (result)
        return result == MORE_DATA ? NOT_SUPPORTED : result;
    // The transaction planner also excludes level zero. Parent selection
    // needs inheritance rules that are not available in this session pass.
    if (length && (!plan->flat_features || length != 3 || upper(local[0]) != 'A' ||
                   upper(local[1]) != 'L' || upper(local[2]) != 'L'))
        return NOT_SUPPORTED;
    static const Unit *const selections[] = {L"ADDSOURCE", L"REMOVE", L"ADVERTISE",
                                              L"ADDDEFAULT", L"COMPADDLOCAL", L"COMPADDSOURCE",
                                              L"REINSTALL"};
    for (unsigned i = 0; i < sizeof selections / sizeof selections[0]; ++i) {
        unsigned n = 0;
        unsigned r = MsiGetPropertyW(session, selections[i], NULL, &n);
        if (r || n)
            return r ? r : NOT_SUPPORTED;
    }
    Unit value[24];
    unsigned n = 24;
    int level = 1;
    unsigned status = MsiGetPropertyW(session, L"INSTALLLEVEL", value, &n);
    if (status || (n && (!cond_integer(value, n, &level) || level < 0)))
        return status ? status : INVALID;
    plan->finished = 0;
    for (unsigned i = 0; i < plan->count; ++i) {
        plan->entries[i].selected = 0;
        plan->entries[i].costed_level = plan->entries[i].level;
        plan->entries[i].conditioned = 0;
    }
    // The planner does not look at them either if ADDLOCAL names the features.
    status = length ? 0 : feature_conditions(session, package, plan);
    if (status)
        return status;
    if (action_has_rows(package, L"FeatureComponents")) {
        struct View *v = allocate(sizeof(*v));
        if (!v)
            return NO_MEMORY;
        lock_slots();
        if (!open_table(package, v, L"FeatureComponents") ||
            !cost_column(package, v, 0, L"Feature_", 2, 1) ||
            !cost_column(package, v, 1, L"Component_", 2, 1)) {
            status = OPEN_FAILED;
        } else {
            for (unsigned i = 0; i < v->rows; ++i) {
                unsigned fid = u16(v->data.p + 2 * i);
                unsigned cid = u16(v->data.p + v->columns[1].offset + 2 * i);
                if (fid >= plan->count || cid >= plan->count ||
                    !plan->entries[fid].feature || !plan->entries[cid].directory) {
                    status = OPEN_FAILED;
                    break;
                }
                unsigned minimum = plan->entries[fid].costed_level;
                if (minimum && (length || minimum <= (unsigned)level))
                    plan->entries[cid].selected = 1;
            }
        }
        finish(0);
        free_view(v);
        if (status)
            return status;
    }
    uint64_t bytes = 0;
    for (unsigned i = 1; i < plan->count; ++i) {
        struct CostEntry *e = &plan->entries[i];
        if (!e->selected)
            continue;
        if (e->condition) {
            Unit expr[256];
            if (!dir_text(package, e->condition, expr, 256))
                return OPEN_FAILED;
            int enabled = MsiEvaluateConditionW(session, expr);
            if (enabled != 0 && enabled != 1)
                return NOT_SUPPORTED;
            e->selected = enabled;
        }
        if (e->selected)
            bytes += e->bytes;
    }
    status = resolve_cost_directories(session, db, package, NULL, NULL);
    if (status)
        return status;
    // Windows reports volume cost in 512-byte units. Avoid 64-bit division
    // helpers in the freestanding x86 DLL.
    uint64_t sectors = (bytes + 511) >> 9;
    if (sectors > UINT32_MAX)
        return NOT_SUPPORTED;
    unsigned units = (unsigned)sectors;
    n = 23;
    value[n] = 0;
    do {
        value[--n] = '0' + units % 10;
        units /= 10;
    } while (units);
    status = MsiSetPropertyW(session, L"PrimaryVolumeSpaceRequired", value + n);
    if (!status)
        status = MsiSetPropertyW(session, L"CostingComplete", L"1");
    plan->finished = !status;
    return status;
}
