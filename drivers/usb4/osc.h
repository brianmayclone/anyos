// SPDX-License-Identifier: MIT
// Called once while the system bus namespace is loaded. These two _OSC
// evaluations query support only. No request transfers control from firmware.
static uacpi_bool usb4_osc_query(const uacpi_u8 uuid[16], uacpi_u32 count,
                                 uacpi_u32 bit)
{
    uacpi_u32 caps[3] = {1, 0, 0};
    caps[count - 1] = bit;
    uacpi_object *args[4] = {
        uacpi_object_create_buffer((uacpi_data_view){.const_bytes=uuid,.length=16}),
        uacpi_object_create_integer(1),
        uacpi_object_create_integer(count),
        uacpi_object_create_buffer((uacpi_data_view){
            .const_bytes=(const uacpi_u8 *)caps,.length=count*4}),
    };
    uacpi_object *result = UACPI_NULL;
    uacpi_data_view bytes;
    uacpi_bool offered = UACPI_FALSE;
    if (args[0] && args[1] && args[2] && args[3] &&
        uacpi_eval_buffer(uacpi_namespace_root(), "\\_SB._OSC",
                          &(uacpi_object_array){args,4}, &result) == UACPI_STATUS_OK &&
        uacpi_object_get_buffer(result, &bytes) == UACPI_STATUS_OK &&
        bytes.length == count*4) {
        __builtin_memcpy(caps, bytes.const_bytes, bytes.length);
        offered = !(caps[0] & ~1u) && caps[count-1] == bit &&
                  (count == 2 || caps[1] == 0);
    }
    if (result) uacpi_object_unref(result);
    for (unsigned i=0; i<4; ++i)
        if (args[i]) uacpi_object_unref(args[i]);
    return offered;
}

static uacpi_u8 usb4_osc_probe(void)
{
    static const uacpi_u8 system_bus[] = {
        0x6e,0xb0,0x11,0x08,0x27,0x4a,0xf9,0x44,
        0x8d,0x60,0x3c,0xbb,0xc2,0x2e,0x7b,0x48
    };
    static const uacpi_u8 usb[] = {
        0x3a,0xd1,0xa0,0x23,0xab,0x26,0x6c,0x48,
        0x9c,0x5f,0x0f,0xfa,0x52,0x5a,0x57,0x5a
    };
    if (!usb4_osc_query(system_bus, 2, 1u<<18)) return 0;
    // Query DP alone. Do not request PCIe tunneling or cross-domain access.
    return usb4_osc_query(usb, 3, 2) ? 2 : 1;
}
