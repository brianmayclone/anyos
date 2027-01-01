// SPDX-License-Identifier: MIT
// Build as for tests/drivers/touchpad_aml.c. Pass ax201_board.aml first,
// then the same five path arguments as the touchpad harness.
#define main pad_suite
#include "touchpad_aml.c"
#undef main

static unsigned probe_path(const uint32_t *path, size_t depth, unsigned mode,
                           uint8_t out[QUZ_BOARD_BYTES])
{
    const uint32_t other = 19 << 16;
    memset(&quz_board, 0, sizeof quz_board);
    assert(anyos_quz_limits(path, depth, out, QUZ_BOARD_BYTES) == 0);
    anyos_quz_request(path, depth);
    anyos_quz_request(&other, 1); // only the first radio is served
    tables(mode, 0);
    uacpi_u32 found = false;
    assert(anyos_firmware_discover(NULL, 0, &found, NULL) == UACPI_STATUS_OK);
    assert(!found && !powered);
    assert(!anyos_quz_limits(path, depth, NULL, QUZ_BOARD_BYTES));
    assert(!anyos_quz_limits(path, depth, out, 10));
    assert(!anyos_quz_limits(&other, 1, out, QUZ_BOARD_BYTES));
    return anyos_quz_limits(path, depth, out, QUZ_BOARD_BYTES);
}

static unsigned probe(unsigned function, unsigned mode, uint8_t out[QUZ_BOARD_BYTES])
{
    const uint32_t path = 20 << 16 | function;
    return probe_path(&path, 1, mode, out);
}

int main(int argc, char **argv)
{
    assert(argc == 8 && !quz_parse_wrds(NULL));
    dsdt_len = load_table(argv[1], dsdt);
    uint8_t data[QUZ_BOARD_BYTES] = {0};
    assert(probe(3, 0, data) == 1); // truncated
    assert(probe(2, 1, data) == 4); // the platform describes no limit
    assert(probe(5, 1, data) == 4); // profile present but disabled
    for (unsigned i=0; i<QUZ_BOARD_BYTES; ++i) assert(!data[i]);
    assert(probe(3, 1, data) == 3);
    for (unsigned i=0; i<5; ++i) assert(data[i] == 10 + i && data[11 + i] == 15 + i);
    for (unsigned i=5; i<QUZ_BOARD_BYTES; ++i) assert((i >= 11 && i < 16) || !data[i]);
    // Revision 1 limits with alternatives, antenna gain and averaging
    // tables present, as shipped in notebooks. Only WRDS and WGDS apply.
    assert(probe(4, 1, data) == 3);
    for (unsigned i=0; i<22; ++i) assert(data[i] == 1 + i);
    assert(data[22] == 2); // regional revision 1
    for (unsigned p=0; p<3; ++p) for (unsigned i=0; i<9; ++i) // 6 GHz follows 5 GHz
        assert(data[23 + 9 * p + i] == 100 + 6 * p + (i < 6 ? i : i - 3));
    for (unsigned i=27; i<72; ++i) assert(!data[23 + i]);
    // Revision 3 lists its profile count and its own 6 GHz band.
    assert(probe(6, 1, data) == 3 && data[22] == 1);
    for (unsigned i=0; i<27; ++i) assert(data[23 + i] == 1 + i);
    // A malformed regional table never weakens the chain limits.
    assert(probe(7, 1, data) == 3 && data[0] == 10 && !data[22]);
    // A plug-in card finds its tables at the slot below the root port, and
    // never those of another port or of the integrated controller.
    const uint32_t slot[] = {0x001c0000, 0}, wrong[] = {0x001c0001, 0}, deep[] = {0x001c0000, 0, 0};
    assert(probe_path(slot, 2, 1, data) == 3 && data[0] == 60 && data[15] == 69);
    memset(data, 0, sizeof data);
    assert(probe_path(wrong, 2, 1, data) == 4 && !data[0]);
    assert(probe_path(deep, 3, 1, data) == 4 && !data[0]);
    assert(probe_path(slot + 1, 1, 1, data) == 4 && !data[0]);
    memset(&quz_board, 0, sizeof quz_board);
    puts("AX201 WRDS fixture passed");
    return pad_suite(argc-1, argv+1);
}
