/* SPDX-License-Identifier: MIT
 * Methods of the firmware that the driver of a graphics card asks for. In a
 * notebook the BIOS of the second card and its power settings are only there.
 * A driver reaches the device of its own card and what is below it.
 *
 * Arguments have the form of ACPI_METHOD_ARGUMENT: type and length with 16 bits
 * each, then the data with at least four bytes. Runs on the power worker. */

/* Shared with kernel/src/arch/x86/acpi_pm/methods.rs */
enum { GRAPHICS_DONE, GRAPHICS_NO_DEVICE, GRAPHICS_NO_METHOD, GRAPHICS_INVALID, GRAPHICS_FAILED };
enum { ARGUMENT_INTEGER, ARGUMENT_STRING, ARGUMENT_BUFFER, ARGUMENT_PACKAGE, ARGUMENT_DEPTH = 4 };

static uacpi_object *graphics_input(const uacpi_u8 **at, const uacpi_u8 *end, unsigned depth)
{
    const uacpi_u8 *p = *at;
    if (end - p < 4) return UACPI_NULL;
    unsigned type = p[0] | p[1] << 8, length = p[2] | p[3] << 8;
    p += 4;
    if ((uacpi_size)(end - p) < length) return UACPI_NULL;
    unsigned whole = length < 4 ? 4 : length;
    *at = (uacpi_size)(end - p) < whole ? end : p + whole;
    uacpi_data_view view = {.const_bytes = p, .length = length};
    if (type == ARGUMENT_INTEGER) {
        uacpi_u64 value = 0;
        if (!length || length > 8) return UACPI_NULL;
        for (unsigned i = 0; i < length; ++i) value |= (uacpi_u64)p[i] << 8 * i;
        return uacpi_object_create_integer(value);
    }
    if (type == ARGUMENT_STRING) return uacpi_object_create_string(view);
    if (type == ARGUMENT_BUFFER) return uacpi_object_create_buffer(view);
    if (type != ARGUMENT_PACKAGE || depth == ARGUMENT_DEPTH) return UACPI_NULL;
    uacpi_object *parts[16], *all = UACPI_NULL;
    const uacpi_u8 *last = p + length;
    unsigned count = 0;
    while (p < last && count < 16 && (parts[count] = graphics_input(&p, last, depth + 1))) ++count;
    if (p == last) all = uacpi_object_create_package((uacpi_object_array){.objects = parts, .count = count});
    while (count) uacpi_object_unref(parts[--count]);
    return all;
}

/* Counts everything, writes only what fits. */
struct graphics_output {
    uacpi_u8 *to;
    uacpi_size room, used;
};
static void graphics_put(struct graphics_output *out, const void *from, uacpi_size bytes)
{
    const uacpi_u8 *p = from;
    for (uacpi_size i = 0; i < bytes; ++i, ++out->used)
        if (out->used < out->room) out->to[out->used] = p ? p[i] : 0;
}
static uacpi_bool graphics_give(struct graphics_output *out, unsigned type, const void *from, uacpi_size bytes)
{
    if (bytes > 0xffff) return UACPI_FALSE;
    uacpi_u16 head[2] = {(uacpi_u16)type, (uacpi_u16)bytes};
    graphics_put(out, head, sizeof head);
    graphics_put(out, from, bytes);
    if (bytes < 4) graphics_put(out, UACPI_NULL, 4 - bytes);
    return UACPI_TRUE;
}
static uacpi_bool graphics_output(struct graphics_output *out, uacpi_object *object, unsigned depth)
{
    uacpi_data_view view;
    uacpi_object_array list;
    uacpi_u64 value;
    switch (uacpi_object_get_type(object)) {
    case UACPI_OBJECT_INTEGER:
        return uacpi_object_get_integer(object, &value) == UACPI_STATUS_OK &&
            graphics_give(out, ARGUMENT_INTEGER, &value, value >> 32 ? 8 : 4);
    case UACPI_OBJECT_STRING:
        return uacpi_object_get_string(object, &view) == UACPI_STATUS_OK &&
            graphics_give(out, ARGUMENT_STRING, view.const_bytes, view.length);
    case UACPI_OBJECT_BUFFER:
        return uacpi_object_get_buffer(object, &view) == UACPI_STATUS_OK &&
            graphics_give(out, ARGUMENT_BUFFER, view.const_bytes, view.length);
    case UACPI_OBJECT_PACKAGE: {
        struct graphics_output inside = {0};
        if (depth == ARGUMENT_DEPTH || uacpi_object_get_package(object, &list) != UACPI_STATUS_OK) return UACPI_FALSE;
        for (uacpi_size i = 0; i < list.count; ++i)
            if (!graphics_output(&inside, list.objects[i], depth + 1)) return UACPI_FALSE;
        if (inside.used > 0xffff) return UACPI_FALSE;
        uacpi_u16 head[2] = {ARGUMENT_PACKAGE, (uacpi_u16)inside.used};
        graphics_put(out, head, sizeof head);
        for (uacpi_size i = 0; i < list.count; ++i) graphics_output(out, list.objects[i], depth + 1);
        if (inside.used < 4) graphics_put(out, UACPI_NULL, 4 - inside.used);
        return UACPI_TRUE;
    }
    default:
        /* An empty place in a package */
        value = 0;
        return graphics_give(out, ARGUMENT_INTEGER, &value, 4);
    }
}

static uacpi_bool graphics_below(uacpi_namespace_node *node, uacpi_namespace_node *top)
{
    while (node && node != top) node = uacpi_namespace_node_parent(node);
    return node != UACPI_NULL;
}
/* The method in the device behind `steps`, each the _ADR of a device below the last
 * one. Firmware may describe a slot twice, so each description is looked at. */
static uacpi_namespace_node *graphics_find(uacpi_namespace_node *parent, const uacpi_u32 *step, unsigned steps,
                                           const char *method, uacpi_bool *device)
{
    uacpi_namespace_node *node = UACPI_NULL;
    while (uacpi_namespace_node_next_typed(parent, &node, UACPI_OBJECT_DEVICE_BIT) == UACPI_STATUS_OK) {
        uacpi_u64 address;
        uacpi_namespace_node *found = UACPI_NULL;
        if (uacpi_eval_adr(node, &address) != UACPI_STATUS_OK) continue;
        /* No slot of the bus is 0xffff: this is an output, of which drivers know the lower half. */
        uacpi_u32 known = *step >> 16 == 0xffff ? 0xffff : 0xffffffff;
        if (((uacpi_u32)address & known) != (*step & known)) continue;
        if (steps > 1) {
            found = graphics_find(node, step + 1, steps - 1, method, device);
        } else {
            *device = UACPI_TRUE;
            if (uacpi_namespace_node_find(*method == '\\' ? UACPI_NULL : node, method, &found) != UACPI_STATUS_OK ||
                !graphics_below(found, node) || found == node)
                found = UACPI_NULL;
        }
        if (found) return found;
    }
    return UACPI_NULL;
}

/* `used` gets the size of the whole result, also if it does not fit, `results` the
 * number of arguments. A package at the top comes as its parts. */
uacpi_u32 anyos_graphics_method(const uacpi_u32 *step, uacpi_u32 steps, const char *method,
                                const uacpi_u8 *input, uacpi_size bytes, uacpi_u32 count,
                                uacpi_u8 *to, uacpi_size room, uacpi_size *used, uacpi_u32 *results)
{
    static const char *roots[] = {"PNP0A08", "PNP0A03", UACPI_NULL};
    uacpi_namespace_node *bus = uacpi_namespace_get_predefined(UACPI_PREDEFINED_NAMESPACE_SB);
    uacpi_namespace_node *root = UACPI_NULL, *node = UACPI_NULL;
    uacpi_bool device = UACPI_FALSE;
    uacpi_object *args[7], *result = UACPI_NULL;
    uacpi_u32 made = 0, status = GRAPHICS_INVALID;
    *used = *results = 0;
    if (!power_bus.retained || !steps || steps > 8) return GRAPHICS_NO_DEVICE;
    while (!node && uacpi_namespace_node_next_typed(bus, &root, UACPI_OBJECT_DEVICE_BIT) == UACPI_STATUS_OK)
        if (uacpi_device_matches_pnp_id(root, roots) && optional_zero(root, "_SEG") && optional_zero(root, "_BBN"))
            node = graphics_find(root, step, steps, method, &device);
    if (!node) return device ? GRAPHICS_NO_METHOD : GRAPHICS_NO_DEVICE;
    const uacpi_u8 *end = input + bytes;
    while (made < count && made < 7 && (args[made] = graphics_input(&input, end, 0))) ++made;
    if (made == count) {
        uacpi_object_array list = {.objects = args, .count = count};
        uacpi_status st = uacpi_eval(node, UACPI_NULL, &list, &result);
        status = st == UACPI_STATUS_OK ? GRAPHICS_DONE : GRAPHICS_FAILED;
        if (st != UACPI_STATUS_OK) discovery_failure("graphics method failed", st);
    }
    while (made) uacpi_object_unref(args[--made]);
    if (!result) return status;
    struct graphics_output out = {.to = to, .room = room};
    uacpi_object_array list = {.objects = &result, .count = 1};
    if (uacpi_object_get_type(result) == UACPI_OBJECT_PACKAGE &&
        uacpi_object_get_package(result, &list) != UACPI_STATUS_OK) list.count = 0;
    for (uacpi_size i = 0; i < list.count && status == GRAPHICS_DONE; ++i)
        if (!graphics_output(&out, list.objects[i], 0)) status = GRAPHICS_FAILED;
    *used = out.used;
    *results = (uacpi_u32)list.count;
    uacpi_object_unref(result);
    return status;
}
