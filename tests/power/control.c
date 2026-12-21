// Exercise the shared boot namespace and a changing mock EC, without host I/O.
#define main touchpad_fixture_main
#include "../drivers/touchpad_aml.c"
#undef main

static unsigned calls;
static uint32_t ec[256];
static uint32_t read_byte(uint8_t offset)
{
    assert(offset >= 0x20 && offset <= 0x25);
    calls++;
    return ec[offset];
}

int main(int argc, char **argv)
{
    assert(argc == 2);
    dsdt_len = load_table(argv[1], dsdt);
    tables(0, 0);
    uacpi_bool found;
    anyos_request_power();
    assert(anyos_firmware_discover(NULL, &found, NULL) == UACPI_STATUS_OK);
    assert(anyos_power_init(read_byte));
    struct power_pack packs[8];
    uint32_t ac;
    for (unsigned sample = 0; sample < 5; sample++) {
        memset(packs, 0xff, sizeof packs);
        calls = 0;
        ec[0x20] = sample == 3 ? POWER_UNKNOWN : sample == 1;
        ec[0x21] = sample != 2;
        ec[0x22] = sample + 1;
        ec[0x23] = 1;
        ec[0x24] = 0xa0;
        ec[0x25] = 0x0f;
        assert(anyos_power_read(packs, &ac) == 1);
        assert(ac == ec[0x20]);
        if (sample == 3) {
            assert(calls == 1 && packs[0].status == POWER_UNKNOWN);
        } else if (sample == 2) {
            assert(packs[0].status == 15 && packs[0].remaining == POWER_UNKNOWN);
        } else {
            assert(packs[0].status == 31 && packs[0].unit == 0);
            assert(packs[0].state == (sample == 1 ? 2 : 1));
            assert(packs[0].remaining == 257 + sample && packs[0].full == 4000);
        }
    }
    uacpi_state_reset();
    puts("PASS dynamic AC, BAT0, EC, removal, timeout and recovery");
    return 0;
}
