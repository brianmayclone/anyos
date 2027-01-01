// Methods that the driver of a graphics card asks for, against a model of the
// firmware. No access to the host's hardware.
#define WMI_TEST
#include "events.c"

static const uacpi_u32 first[] = {0x20000}, panel[] = {0x20000, 0xffff0400}, second[] = {0x1c0004, 0};
static uint8_t answer[8192];
static uacpi_size used;
static uacpi_u32 results;

static uacpi_u32 ask_in(const uacpi_u32 *path, unsigned steps, const char *method, const void *input,
                        size_t bytes, unsigned count, size_t room)
{
    memset(answer, 0xee, sizeof answer);
    return anyos_graphics_method(path, steps, method, input, bytes, count, answer, room, &used, &results);
}
#define ASK(path, method, input, count, room) \
    ask_in(path, sizeof path / sizeof *path, method, input, sizeof input, count, room)
static const uint8_t nothing[1];

static void is(size_t at, unsigned type, const void *data, unsigned length)
{
    assert((answer[at] | answer[at + 1] << 8) == (int)type && (answer[at + 2] | answer[at + 3] << 8) == (int)length);
    assert(!memcmp(answer + at + 4, data, length));
}

int main(int argc, char **argv)
{
    uacpi_u32 found;
    assert(argc == 2);
    load(argv[1]);
    /* Before the power worker has the namespace there is no answer. */
    assert(ASK(first, "WHO", nothing, 0, 64) == GRAPHICS_NO_DEVICE);
    anyos_request_power();
    assert(anyos_firmware_discover(NULL, 0, &found, NULL) == UACPI_STATUS_OK);
    assert(power_bus.retained);

    assert(ASK(first, "WHO", nothing, 0, 64) == GRAPHICS_DONE && results == 1 && used == 10);
    is(0, ARGUMENT_STRING, "first", 6);
    assert(ASK(second, "WHO", nothing, 0, 64) == GRAPHICS_DONE);
    is(0, ARGUMENT_STRING, "second", 7);
    assert(ASK(second, "WIDE", nothing, 0, 64) == GRAPHICS_DONE && used == 12);
    is(0, ARGUMENT_INTEGER, "\x88\x77\x66\x55\x44\x33\x22\x11", 8);
    assert(ASK(second, "NONE", nothing, 0, 64) == GRAPHICS_DONE && !results && !used);

    /* A part of the BIOS. The size is known although the buffer is too small. */
    static const uint8_t rom[] = {0,0,4,0, 0,0,0,0, 0,0,4,0, 0,0x10,0,0};
    assert(ASK(second, "_ROM", rom, 2, sizeof answer) == GRAPHICS_DONE && used == 4 + 4096);
    static uint8_t bios[4096] = {0x55, 0xaa, 0x0c};
    is(0, ARGUMENT_BUFFER, bios, sizeof bios);
    assert(ASK(second, "_ROM", rom, 2, 100) == GRAPHICS_DONE && used == 4 + 4096 && answer[100] == 0xee);

    /* Every kind goes in and comes back. */
    static const uint8_t dsm[] = {
        2,0,16,0, 1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16, 0,0,4,0, 2,1,0,0, 0,0,8,0, 9,0,0,0,1,0,0,0,
        3,0,16,0, 1,0,3,0, 'a','b',0,0, 0,0,4,0, 5,0,0,0,
    };
    assert(ASK(second, "_DSM", dsm, 4, 256) == GRAPHICS_DONE && results == 5);
    is(0, ARGUMENT_BUFFER, dsm + 4, 16);
    is(20, ARGUMENT_INTEGER, "\2\1\0", 4);
    is(28, ARGUMENT_INTEGER, "\x9\0\0\0\1\0\0", 8);
    is(40, ARGUMENT_STRING, "ab", 3);
    static const uint8_t inner[] = {0,0,4,0, 5,0,0,0, 0,0,4,0, 7,0,0,0};
    is(48, ARGUMENT_PACKAGE, inner, 16);
    assert(used == 68);

    /* Below the card by name, and from the top if it is there */
    assert(ASK(first, "LCD0._DCS", nothing, 0, 64) == GRAPHICS_DONE);
    is(0, ARGUMENT_INTEGER, "\x1f\0\0", 4);
    assert(ASK(second, "\\_SB.PCI0.RP05.PEGP.WHO", nothing, 0, 64) == GRAPHICS_DONE);
    assert(ASK(second, "\\_SB.PCI0.GFX0.WHO", nothing, 0, 64) == GRAPHICS_NO_METHOD);
    assert(ASK(second, "\\_SB.AWAY", nothing, 0, 64) == GRAPHICS_NO_METHOD);
    assert(ASK(second, "AWAY", nothing, 0, 64) == GRAPHICS_NO_METHOD);
    /* A device below the card by the lower half of its address */
    assert(ASK(panel, "_DCS", nothing, 0, 64) == GRAPHICS_DONE);

    static const uacpi_u32 other[] = {0x1c0005, 0};
    assert(ASK(other, "WHO", nothing, 0, 64) == GRAPHICS_NO_DEVICE);
    assert(ASK(second, "BAD", nothing, 0, 64) == GRAPHICS_FAILED);
    /* Lengths that lead out of the buffer, a kind that does not exist, too few */
    for (size_t cut = 0; cut < sizeof dsm - 4; ++cut) {
        uint8_t *part = malloc(cut + 1);
        memcpy(part, dsm, cut);
        assert(ask_in(second, 2, "_DSM", part, cut, 4, 256) == GRAPHICS_INVALID);
        free(part);
    }
    static const uint8_t strange[] = {9,0,4,0, 1,0,0,0}, empty[] = {0,0,0,0, 0,0,0,0};
    assert(ASK(second, "WHO", strange, 1, 64) == GRAPHICS_INVALID);
    assert(ASK(second, "WHO", empty, 1, 64) == GRAPHICS_INVALID);
    puts("PASS graphics methods");
    return 0;
}
