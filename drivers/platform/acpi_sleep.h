/* SPDX-License-Identifier: MIT */
/* Sleep states of the firmware. The power worker prepares and ends them. The
 * two functions in the middle run without interrupts on the only CPU left. */
#include <uacpi/sleep.h>

static uacpi_bool wake_ready;

/* Let this device end the sleep. Its event also stays a normal one. */
static void wake_source(uacpi_namespace_node *node)
{
    uacpi_object *obj;
    uacpi_object_array values;
    uacpi_u64 gpe, deepest;
    if (uacpi_eval_simple_package(node, "_PRW", &obj) != UACPI_STATUS_OK) return;
    if (uacpi_object_get_package(obj, &values) == UACPI_STATUS_OK && values.count >= 2 &&
        uacpi_object_get_integer(values.objects[0], &gpe) == UACPI_STATUS_OK &&
        uacpi_object_get_integer(values.objects[1], &deepest) == UACPI_STATUS_OK &&
        gpe < 0x100 && deepest >= 3 &&
        uacpi_setup_gpe_for_wake(UACPI_NULL, (uacpi_u16)gpe, node) == UACPI_STATUS_OK)
        uacpi_enable_gpe_for_wake(UACPI_NULL, (uacpi_u16)gpe);
    uacpi_object_unref(obj);
}
static uacpi_iteration_decision wake_device(void *unused, uacpi_namespace_node *node, uacpi_u32 depth)
{
    /* Lid, power and sleep button, keyboards */
    static const char *const ids[] = {"PNP0C0D", "PNP0C0C", "PNP0C0E", "PNP0303", "PNP030B", UACPI_NULL};
    if (uacpi_device_matches_pnp_id(node, ids)) wake_source(node);
    return UACPI_ITERATION_DECISION_CONTINUE;
}

uacpi_u32 anyos_sleep_supported(uacpi_u32 state)
{
    uacpi_namespace_node *node;
    char name[] = "_S0_";
    name[2] = (char)('0' + state);
    return event_bus.running &&
           uacpi_namespace_node_find(UACPI_NULL, name, &node) == UACPI_STATUS_OK;
}
uacpi_u32 anyos_sleep_prepare(uacpi_u32 state)
{
    /* A computer that is switched off comes back with its button only. */
    if (state == 5) wake_ready = UACPI_TRUE;
    if (!wake_ready) {
        uacpi_namespace_for_each_child(uacpi_namespace_root(), wake_device, UACPI_NULL,
                                       UACPI_OBJECT_DEVICE_BIT, 64, UACPI_NULL);
        wake_ready = UACPI_TRUE;
    }
    return uacpi_prepare_for_sleep_state((uacpi_sleep_state)state) == UACPI_STATUS_OK;
}
uacpi_u32 anyos_sleep_enter(uacpi_u32 state)
{
    return uacpi_enter_sleep_state((uacpi_sleep_state)state) == UACPI_STATUS_OK;
}
void anyos_sleep_leave(uacpi_u32 state)
{
    uacpi_prepare_for_wake_from_sleep_state((uacpi_sleep_state)state);
}
void anyos_sleep_end(uacpi_u32 state)
{
    uacpi_wake_from_sleep_state((uacpi_sleep_state)state);
    intel_keys_start();
    wmi_start();
    vendor_start();
}
