/* Shared by the deferred AML worker and its host tests. Never take port
 * addresses from firmware: only confirm the legacy route supported by x86. */
static uacpi_u8 keyboard_result;

enum keyboard_state {
    KBD_NONE, KBD_READY, KBD_DISABLED, KBD_BAD_RESOURCES, KBD_AMBIGUOUS
};

uacpi_u8 anyos_keyboard_result(void)
{
    return keyboard_result;
}

static uacpi_bool keyboard_route(uacpi_namespace_node *node)
{
    uacpi_resources *rs;
    unsigned seen = 0;
    if (uacpi_get_current_resources(node, &rs) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    for (uacpi_resource *r = rs->entries; r->type != UACPI_RESOURCE_TYPE_END_TAG;
         r = UACPI_NEXT_RESOURCE(r)) {
        unsigned bit;
        if (r->type == UACPI_RESOURCE_TYPE_IRQ) {
            const uacpi_resource_irq *irq = &r->irq;
            if (irq->num_irqs != 1 || irq->irqs[0] != 1 ||
                irq->triggering != UACPI_TRIGGERING_EDGE ||
                irq->polarity != UACPI_POLARITY_ACTIVE_HIGH ||
                irq->sharing != UACPI_EXCLUSIVE)
                goto invalid;
            bit = 4;
        } else {
            uacpi_u16 port;
            if (r->type == UACPI_RESOURCE_TYPE_IO && r->io.length == 1 &&
                r->io.minimum == r->io.maximum)
                port = r->io.minimum;
            else if (r->type == UACPI_RESOURCE_TYPE_FIXED_IO && r->fixed_io.length == 1)
                port = r->fixed_io.address;
            else
                goto invalid;
            if (port != 0x60 && port != 0x64) goto invalid;
            bit = port == 0x60 ? 1 : 2;
        }
        if (seen & bit) goto invalid;
        seen |= bit;
    }
    uacpi_free_resources(rs);
    return seen == 7;
invalid:
    uacpi_free_resources(rs);
    return UACPI_FALSE;
}

static uacpi_bool keyboard_enabled(uacpi_namespace_node *node)
{
    for (uacpi_namespace_node *parent = uacpi_namespace_node_parent(node);
         parent && parent != uacpi_namespace_root();
         parent = uacpi_namespace_node_parent(parent)) {
        uacpi_object_type type;
        if (uacpi_namespace_node_type(parent, &type) != UACPI_STATUS_OK ||
            (type == UACPI_OBJECT_DEVICE && !usable(parent)))
            return UACPI_FALSE;
    }
    return usable(node);
}

static uacpi_iteration_decision keyboard_candidate(void *ctx, uacpi_namespace_node *node,
                                                    uacpi_u32 depth)
{
    static const char *ids[] = {"PNP0303", "PNP030B", UACPI_NULL};
    (void)ctx;
    (void)depth;
    if (!anyos_node_usable(node) || !uacpi_device_matches_pnp_id(node, ids))
        return UACPI_ITERATION_DECISION_CONTINUE;
    if (!keyboard_enabled(node)) {
        if (keyboard_result == KBD_NONE) keyboard_result = KBD_DISABLED;
    } else if (keyboard_result == KBD_READY || keyboard_result == KBD_BAD_RESOURCES ||
               keyboard_result == KBD_AMBIGUOUS) {
        keyboard_result = KBD_AMBIGUOUS;
    } else {
        keyboard_result = keyboard_route(node) ? KBD_READY : KBD_BAD_RESOURCES;
    }
    return UACPI_ITERATION_DECISION_CONTINUE;
}

static void anyos_keyboard_scan(void)
{
    keyboard_result = KBD_NONE;
    if (uacpi_namespace_for_each_child(uacpi_namespace_root(), keyboard_candidate,
            UACPI_NULL, UACPI_OBJECT_DEVICE_BIT, 32, UACPI_NULL) != UACPI_STATUS_OK)
        keyboard_result = KBD_BAD_RESOURCES;
}
