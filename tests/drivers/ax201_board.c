// SPDX-License-Identifier: MIT
// Build as for tests/drivers/touchpad_aml.c. Pass ax201_board.aml first,
// then the same three path arguments as the touchpad harness.
#define main pad_suite
#include "touchpad_aml.c"
#undef main

static unsigned probe(unsigned function, unsigned mode, uint8_t out[QUZ_BOARD_BYTES])
{
    memset(&quz_board, 0, sizeof quz_board);
    assert(anyos_quz_limits(20, function, out, QUZ_BOARD_BYTES) == 0);
    anyos_quz_request(20, function);
    tables(mode, 0);
    uacpi_bool found = false;
    assert(anyos_firmware_discover(NULL, &found, NULL) == UACPI_STATUS_OK);
    assert(!found && !powered);
    assert(!anyos_quz_limits(20, function, NULL, QUZ_BOARD_BYTES));
    assert(!anyos_quz_limits(20, function, out, 10));
    assert(!anyos_quz_limits(19, function, out, QUZ_BOARD_BYTES));
    return anyos_quz_limits(20, function, out, QUZ_BOARD_BYTES);
}

int main(int argc, char **argv)
{
    assert(argc == 5 && !quz_parse_wrds(NULL));
    dsdt_len = load_table(argv[1], dsdt);
    uint8_t data[QUZ_BOARD_BYTES] = {0};
    assert(probe(3, 0, data) == 1); // truncated
    assert(probe(2, 1, data) == 4); // the platform describes no limit
    assert(probe(5, 1, data) == 4); // profile present but disabled
    for (unsigned i=0; i<QUZ_BOARD_BYTES; ++i) assert(!data[i]);
    assert(probe(3, 1, data) == 3);
    for (unsigned i=0; i<10; ++i) assert(data[i] == 10 + i);
    for (unsigned i=10; i<QUZ_BOARD_BYTES; ++i) assert(!data[i]);
    // Revision 1 limits with alternatives, antenna gain and averaging
    // tables present, as shipped in notebooks. Only WRDS and WGDS apply.
    assert(probe(4, 1, data) == 3);
    assert(data[0] == 1 && data[5] == 12); // 11 bands per chain
    assert(data[10] == 2); // regional revision 1
    for (unsigned i=0; i<18; ++i) assert(data[11 + i] == 100 + i);
    for (unsigned i=18; i<48; ++i) assert(!data[11 + i]);
    // Revision 3 lists its profile count and a 6 GHz band to skip.
    assert(probe(6, 1, data) == 3 && data[10] == 1);
    for (unsigned p=0; p<3; ++p) for (unsigned i=0; i<6; ++i)
        assert(data[11 + 6 * p + i] == 1 + 9 * p + i);
    // A malformed regional table never weakens the chain limits.
    assert(probe(7, 1, data) == 3 && data[0] == 10 && !data[10]);
    memset(&quz_board, 0, sizeof quz_board);
    puts("AX201 WRDS fixture passed");
    return pad_suite(argc-1, argv+1);
}
