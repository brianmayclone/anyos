// Exercise the shared boot namespace and a changing mock EC, without host I/O.
#define main touchpad_fixture_main
#include "../drivers/touchpad_aml.c"
#undef main

static unsigned calls;
static uint32_t ec[256];
static unsigned pages, reads_of_info;
static bool refuse_write;
static uint16_t capacity = 4000, charge;
static uint32_t read_byte(uint8_t offset)
{
    calls++;
    // The selected page decides what the shared window returns.
    if (offset == 0x12 || offset == 0x13) {
        assert(ec[0x10] == 1 || ec[0x10] == 2);
        reads_of_info += ec[0x10] == 1;
        return ((ec[0x10] == 1 ? capacity : charge) >> (8 * (offset - 0x12))) & 255;
    }
    assert(offset >= 0x20 && offset <= 0x22);
    return ec[offset];
}
static uint32_t write_byte(uint8_t offset, uint8_t value)
{
    assert(offset == 0x10); // nothing but the page select may be written
    pages++;
    if (refuse_write) return 0;
    ec[offset] = value;
    return 1;
}

int main(int argc, char **argv)
{
    assert(argc == 2);
    dsdt_len = load_table(argv[1], dsdt);
    tables(0, 0);
    uacpi_u32 found;
    anyos_request_power();
    assert(anyos_firmware_discover(NULL, 0, &found, NULL) == UACPI_STATUS_OK);
    assert(anyos_power_init(read_byte, write_byte));
    struct power_pack packs[8];
    uint32_t ac;
    for (unsigned sample = 0; sample < 5; sample++) {
        memset(packs, 0xff, sizeof packs);
        calls = 0;
        ec[0x20] = sample == 3 ? POWER_UNKNOWN : sample == 1;
        ec[0x21] = sample != 2;
        charge = 257 + sample;
        assert(anyos_power_read(packs, &ac) == 1);
        assert(ac == ec[0x20]);
        if (sample == 3) {
            assert(calls == 1 && packs[0].status == POWER_UNKNOWN);
            assert(anyos_power_stalled());
        } else if (sample == 2) {
            assert(packs[0].status == 15 && packs[0].remaining == POWER_UNKNOWN);
        } else {
            assert(packs[0].status == 31 && packs[0].unit == 0);
            assert(packs[0].state == (sample == 1 ? 2 : 1));
            assert(packs[0].remaining == 257 + sample && packs[0].full == 4000);
            uint32_t more[3];
            anyos_power_details(0, more);
            assert(more[0] == 200 && more[1] == 11000 && more[2] == 5000);
        }
    }
    // The full capacity is cached, the charge is not.
    reads_of_info = pages = 0;
    for (unsigned sample = 0; sample < POWER_INFO_SAMPLES; sample++) {
        charge = 1000 + sample;
        assert(anyos_power_read(packs, &ac) == 1);
        assert(packs[0].remaining == 1000 + sample && packs[0].full == 4000);
        assert(!anyos_power_stalled());
    }
    assert(!reads_of_info && pages == POWER_INFO_SAMPLES);
    capacity = 3900;
    assert(anyos_power_read(packs, &ac) == 1);
    assert(reads_of_info == 2 && packs[0].full == 3900);
    // A stalled write ends the sample without mixing pages.
    refuse_write = true;
    memset(packs, 0xff, sizeof packs);
    assert(anyos_power_read(packs, &ac) == 1);
    assert(anyos_power_stalled() && packs[0].remaining == POWER_UNKNOWN);
    refuse_write = false;
    assert(anyos_power_read(packs, &ac) == 1);
    assert(!anyos_power_stalled() && packs[0].remaining == 1000 + POWER_INFO_SAMPLES - 1);
    // Speeds: used while all processors state the same.
    struct speed_state speeds[SPEED_STATES];
    assert(anyos_speed_states(speeds, 2) == 3);
    assert(speeds[0].mhz == 2667 && speeds[0].control == 21 && speeds[2].control == 9);
    assert(!anyos_speed_states(speeds, 3)); // more run than the firmware names
    static const char *broken[] = {"\\_SB.CPU1.NEXT", "\\_SB.CPU1.LESS", "\\_SB.CPU1.PORT"};
    for (unsigned i = 0; i < 3; i++) { // other value, unreadable list, status in a port
        assert(uacpi_execute_simple(NULL, broken[i]) == UACPI_STATUS_OK);
        assert(!anyos_speed_states(speeds, 2));
        assert(uacpi_execute_simple(NULL, "\\_SB.CPU1.GOOD") == UACPI_STATUS_OK);
        assert(anyos_speed_states(speeds, 2) == 3);
    }
    assert(uacpi_execute_simple(NULL, "\\_SB.CPU2.SHOW") == UACPI_STATUS_OK);
    assert(!anyos_speed_states(speeds, 2)); // a processor without _PSS
    assert(uacpi_execute_simple(NULL, "\\_SB.CPU2.HIDE") == UACPI_STATUS_OK);
    assert(anyos_speed_states(speeds, 2) == 3);
    // CPU0 has no limit, the other one names none, or it cannot be read.
    assert(!anyos_speed_limit());
    static const char *unknown[] = {"\\_SB.CPU1.FAIL", "\\_SB.CPU1.LESS", "\\_SB.CPU1.PORT"};
    for (unsigned i = 0; i < 3; i++) { // no number, a number without a list, status in a port
        assert(uacpi_execute_simple(NULL, unknown[i]) == UACPI_STATUS_OK);
        assert(anyos_speed_limit() == SPEEDS_UNREADABLE);
    }
    assert(uacpi_execute_simple(NULL, "\\_SB.CPU1.GOOD") == UACPI_STATUS_OK);
    assert(!anyos_speed_limit());
    // Thermal zones: one answers, one always fails, one has no sensor.
    uacpi_u32 heat[THERMAL_ZONES];
    assert(anyos_thermal_init() == 3);
    ec[0x22] = 47;
    for (unsigned sample = 0; sample < 5; sample++) {
        assert(anyos_thermal_read(heat) == 3);
        assert(heat[0] == 3202 && !heat[1] && !heat[2]);
        assert(thermal_zones.failures[1] == (sample < 3 ? sample + 1 : 3));
    }
    // A stalled controller must not count against the zone.
    ec[0x22] = POWER_UNKNOWN;
    for (unsigned sample = 0; sample < 5; sample++) {
        assert(anyos_thermal_read(heat) == 3 && !heat[0] && anyos_power_stalled());
    }
    ec[0x22] = 200; // not plausible
    assert(anyos_thermal_read(heat) == 3 && !heat[0]);
    ec[0x22] = 60;
    assert(anyos_thermal_read(heat) == 3 && heat[0] == 3332);
    uacpi_state_reset();
    puts("PASS dynamic AC, BAT0, EC pages, removal, timeout and recovery, speeds, thermal zones");
    return 0;
}
