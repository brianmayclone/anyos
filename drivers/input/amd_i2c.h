extern uacpi_bool anyos_pad_amd_platform(void);

/* AMD FCH DesignWare controllers are ACPI platform devices, not PCI BARs.
 * AMDI0019 requires a PSP grant on every transfer.
 * Require an exact hardware ID, never a generic compatible ID. */
static uacpi_bool amd_pad_bus(uacpi_namespace_node *bus, uacpi_u8 *arbitrated)
{
    uacpi_id_string *id;
    if (!anyos_pad_amd_platform() || !bus || uacpi_eval_hid(bus, &id) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    static const char *names[] = {"AMD0010", "AMDI0010", "AMDI0510", "AMDI0019"};
    uacpi_bool match = UACPI_FALSE;
    for (unsigned n = 0; n < 4; ++n) {
        const char *name = names[n];
        unsigned i = 0;
        while (i < id->size && name[i] && id->value[i] == name[i]) ++i;
        if (i + 1 == id->size && !name[i] && !id->value[i]) {
            *arbitrated = n == 3;
            match = UACPI_TRUE;
            break;
        }
    }
    uacpi_free_id_string(id);
    return match;
}

/* Poll the controller itself. The separate interrupt in the HID child's
 * resources indicates pending reports, not completion of an I2C transfer. */
static uacpi_u32 amd_pad_window(uacpi_namespace_node *bus)
{
    uacpi_resources *rs;
    uacpi_u32 base = 0;
    if (uacpi_get_current_resources(bus, &rs) != UACPI_STATUS_OK) return 0;
    for (uacpi_resource *r = rs->entries; r->type != UACPI_RESOURCE_TYPE_END_TAG;
         r = UACPI_NEXT_RESOURCE(r)) {
        if (r->type == UACPI_RESOURCE_TYPE_EXTENDED_IRQ || r->type == UACPI_RESOURCE_TYPE_IRQ)
            continue;
        if (base || r->type != UACPI_RESOURCE_TYPE_FIXED_MEMORY32) {
            base = 0;
            break;
        }
        uacpi_resource_fixed_memory32 *m = &r->fixed_memory32;
        if (m->write_status != UACPI_WRITABLE || m->length != 4096 ||
            (m->address & 4095) || m->address < 0xfedc2000u || m->address > 0xfedc5000u)
            break;
        base = m->address;
    }
    uacpi_free_resources(rs);
    return base;
}

/* Sample the pad's physical level. The parent IRQ and pin configuration
 * remain firmware-owned, including on shared GPIO controllers. */
static uacpi_bool amd_gpio_info(uacpi_namespace_node *node, struct pad_info *out)
{
    uacpi_id_string *id;
    if (!usable(node) || uacpi_eval_hid(node, &id) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    const char *name = id->size == 8 ? "AMD0030" :
        (id->size == 9 && id->value[7] == '1' ? "AMDI0031" : "AMDI0030");
    uacpi_bool match = id->size == 8 || id->size == 9;
    for (unsigned i = 0; match && i < id->size; ++i)
        match = name[i] == id->value[i];
    uacpi_free_id_string(id);
    if (!match) return UACPI_FALSE;
    uacpi_resources *rs;
    if (uacpi_get_current_resources(node, &rs) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    uacpi_bool found = UACPI_FALSE;
    for (uacpi_resource *r = rs->entries; r->type != UACPI_RESOURCE_TYPE_END_TAG;
         r = UACPI_NEXT_RESOURCE(r)) {
        if (r->type != UACPI_RESOURCE_TYPE_FIXED_MEMORY32) continue;
        uacpi_resource_fixed_memory32 *m = &r->fixed_memory32;
        if (m->address != 0xfed81500u) continue;
        if (found || !m->length || (m->length > 0x300 && m->length != 0x400) || (m->length & 3)) {
            found = UACPI_FALSE;
            break;
        }
        found = UACPI_TRUE;
        out->regions[0][0] = m->address;
        out->regions[0][1] = m->length;
    }
    uacpi_free_resources(rs);
    if (found) {
        for (unsigned i = 0; i < 8; ++i) out->controller[i] = name[i];
        out->shared_parent = 1;
    }
    return found;
}
