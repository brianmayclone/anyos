// SPDX-License-Identifier: MIT
// Build as for tests/drivers/touchpad_aml.c. Pass ax201_board.aml first,
// then the same three path arguments as the touchpad harness.
#define main pad_suite
#include "touchpad_aml.c"
#undef main

static unsigned probe(unsigned function, unsigned mode, uint8_t out[10])
{
    memset(&quz_board, 0, sizeof quz_board);
    assert(anyos_quz_limits(20, function, out, 10) == 0);
    anyos_quz_request(20, function);
    tables(mode, 0);
    uacpi_bool found = false;
    assert(anyos_firmware_discover(NULL, &found, NULL) == UACPI_STATUS_OK);
    assert(!found && !powered);
    assert(!anyos_quz_limits(20, function, NULL, 10));
    assert(!anyos_quz_limits(20, function, out, 9));
    assert(!anyos_quz_limits(19, function, out, 10));
    return anyos_quz_limits(20, function, out, 10);
}

int main(int argc, char **argv)
{
    assert(argc == 5 && !quz_parse_wrds(NULL));
    dsdt_len = load_table(argv[1], dsdt);
    uint8_t data[10] = {0};
    assert(probe(3, 0, data) == 1); // truncated
    assert(probe(4, 1, data) == 2); // additional geographic policy
    assert(quz_board.limits[5] == 12); // revision 1 has 11 bands per chain
    assert(probe(2, 1, data) == 1); // no matching function
    for (unsigned i=0; i<10; ++i) assert(!data[i]);
    assert(probe(3, 1, data) == 3);
    for (unsigned i=0; i<10; ++i) assert(data[i] == 10 + i);
    memset(&quz_board, 0, sizeof quz_board);
    puts("AX201 WRDS fixture passed");
    return pad_suite(argc-1, argv+1);
}
