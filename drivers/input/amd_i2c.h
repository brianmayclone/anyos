extern uacpi_bool anyos_pad_amd_platform(void);

/* AMD FCH DesignWare controllers are ACPI platform devices, not PCI BARs.
 * AMDI0019 needs firmware semaphore arbitration and must not enter this path.
 * Require an exact hardware ID, never a generic compatible ID. */
static uacpi_bool amd_pad_bus(uacpi_namespace_node *bus)
{
    uacpi_id_string *id;
    if (!anyos_pad_amd_platform() || !bus || uacpi_eval_hid(bus, &id) != UACPI_STATUS_OK)
        return UACPI_FALSE;
    static const char *names[] = {"AMD0010", "AMDI0010", "AMDI0510"};
    uacpi_bool match = UACPI_FALSE;
    for (unsigned n = 0; n < 3; ++n) {
        const char *name = names[n];
        unsigned i = 0;
        while (i < id->size && name[i] && id->value[i] == name[i]) ++i;
        if (i + 1 == id->size && !name[i] && !id->value[i]) match = UACPI_TRUE;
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
