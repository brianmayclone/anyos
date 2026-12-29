/* SPDX-License-Identifier: MIT
 * Speeds of the processors (_PCT and _PSS). Only reads what the firmware
 * states; the kernel decides whether to use it.
 */
#define SPEED_STATES 32

struct speed_state {
    uacpi_u32 mhz, control;
};
struct speed_scan {
    struct speed_state states[SPEED_STATES];
    uacpi_u32 count, processors;
    uacpi_bool differs;
};

/* A generic register descriptor of the processor itself (space 0x7F) */
static uacpi_bool own_register(uacpi_object *obj)
{
    uacpi_data_view view;
    return uacpi_object_get_buffer(obj, &view) == UACPI_STATUS_OK && view.length >= 15 &&
           view.const_bytes[0] == 0x82 && view.const_bytes[1] == 12 && !view.const_bytes[2] &&
           view.const_bytes[3] == 0x7f;
}

/* _PCT: control and status register */
static uacpi_bool speed_register(uacpi_namespace_node *node)
{
    uacpi_object *obj;
    uacpi_object_array registers;
    if (uacpi_eval_simple_package(node, "_PCT", &obj) != UACPI_STATUS_OK) return UACPI_FALSE;
    uacpi_bool own = uacpi_object_get_package(obj, &registers) == UACPI_STATUS_OK &&
                     registers.count == 2 && own_register(registers.objects[0]) &&
                     own_register(registers.objects[1]);
    uacpi_object_unref(obj);
    return own;
}

/* Each state: MHz, power, two latencies, control and status value */
static uacpi_bool speed_list(uacpi_namespace_node *node, struct speed_scan *out)
{
    uacpi_object *obj;
    uacpi_object_array list, entry;
    uacpi_u64 mhz, control;
    if (uacpi_eval_simple_package(node, "_PSS", &obj) != UACPI_STATUS_OK) return UACPI_FALSE;
    uacpi_bool valid = uacpi_object_get_package(obj, &list) == UACPI_STATUS_OK && list.count &&
                       list.count <= SPEED_STATES;
    for (unsigned i = 0; valid && i < list.count; ++i) {
        valid = uacpi_object_get_package(list.objects[i], &entry) == UACPI_STATUS_OK &&
                entry.count >= 6 &&
                uacpi_object_get_integer(entry.objects[0], &mhz) == UACPI_STATUS_OK &&
                uacpi_object_get_integer(entry.objects[4], &control) == UACPI_STATUS_OK &&
                mhz <= 0xffff && control <= 0xffff;
        if (valid) {
            out->states[i].mhz = (uacpi_u32)mhz;
            out->states[i].control = (uacpi_u32)control;
        }
    }
    out->count = valid ? (uacpi_u32)list.count : 0;
    uacpi_object_unref(obj);
    return valid;
}

static uacpi_bool speed_node(uacpi_namespace_node *node)
{
    static const char *ids[] = {"ACPI0007", UACPI_NULL};
    uacpi_object_type type;
    return uacpi_namespace_node_type(node, &type) == UACPI_STATUS_OK &&
           (type == UACPI_OBJECT_PROCESSOR || uacpi_device_matches_pnp_id(node, ids));
}

static uacpi_iteration_decision speed_processor(void *context, uacpi_namespace_node *node,
                                                uacpi_u32 depth)
{
    struct speed_scan *all = context, one = {0};
    (void)depth;
    if (!speed_node(node) || !usable(node)) return UACPI_ITERATION_DECISION_CONTINUE;
    /* A processor without a list must not get the values of another one. */
    uacpi_u32 processors = all->processors + 1;
    if (!speed_register(node) || !speed_list(node, &one)) {
        all->differs = UACPI_TRUE;
    } else if (!all->count) {
        *all = one;
    } else {
        all->differs = one.count != all->count;
        for (unsigned i = 0; !all->differs && i < one.count; ++i)
            all->differs = one.states[i].mhz != all->states[i].mhz ||
                           one.states[i].control != all->states[i].control;
    }
    all->processors = processors;
    return all->differs ? UACPI_ITERATION_DECISION_BREAK : UACPI_ITERATION_DECISION_CONTINUE;
}

/* The list that all processors share. 0 if there is none, if one cannot be
 * read, if they differ or if the firmware names fewer processors than run. */
uacpi_u32 anyos_speed_states(struct speed_state out[SPEED_STATES], uacpi_u32 running)
{
    struct speed_scan all = {0};
    if (!power_bus.retained ||
        uacpi_namespace_for_each_child(uacpi_namespace_root(), speed_processor, UACPI_NULL,
            UACPI_OBJECT_PROCESSOR_BIT | UACPI_OBJECT_DEVICE_BIT, 64, &all) != UACPI_STATUS_OK ||
        all.differs || all.processors < running)
        return 0;
    for (unsigned i = 0; i < all.count; ++i) out[i] = all.states[i];
    return all.count;
}

#define SPEEDS_UNREADABLE 0xffffffff

/* _PPC: number of the fastest state that is allowed for now. Without it or
 * with 0 all are, and a number behind the end of the list means nothing. */
static uacpi_iteration_decision speed_allowed(void *context, uacpi_namespace_node *node,
                                              uacpi_u32 depth)
{
    uacpi_u32 *lowest = context;
    struct speed_scan one = {0};
    uacpi_u64 state;
    (void)depth;
    if (!speed_node(node) || !usable(node)) return UACPI_ITERATION_DECISION_CONTINUE;
    uacpi_status read = uacpi_eval_simple_integer(node, "_PPC", &state);
    if (read == UACPI_STATUS_NOT_FOUND || (read == UACPI_STATUS_OK && !state))
        return UACPI_ITERATION_DECISION_CONTINUE;
    if (read != UACPI_STATUS_OK || !speed_register(node) || !speed_list(node, &one)) {
        *lowest = SPEEDS_UNREADABLE;
        return UACPI_ITERATION_DECISION_BREAK;
    }
    if (state < one.count && (!*lowest || one.states[state].control < *lowest))
        *lowest = one.states[state].control;
    return UACPI_ITERATION_DECISION_CONTINUE;
}

/* Control value of the fastest state that every processor may use, 0 without
 * a limit, SPEEDS_UNREADABLE if a processor has one that cannot be read */
uacpi_u32 anyos_speed_limit(void)
{
    uacpi_u32 lowest = 0;
    if (power_bus.retained)
        uacpi_namespace_for_each_child(uacpi_namespace_root(), speed_allowed, UACPI_NULL,
            UACPI_OBJECT_PROCESSOR_BIT | UACPI_OBJECT_DEVICE_BIT, 64, &lowest);
    return lowest;
}
