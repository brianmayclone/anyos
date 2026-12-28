// Sizes are powers of two, with a list of free pieces for each. Large ones
// are mappings of their own. A piece begins with 16 bytes that tell its size.
#include "pieces.h"

typedef struct Piece {
    uint64_t size; // with these 16 bytes
    struct Piece *next;
} Piece;

enum { SMALLEST = 5, LARGEST = 15, PAGE = 4096, SUPPLY = 1 << 18 };
static Piece *lists[LARGEST + 1];
static char *supply, *supply_end;
static uint32_t lock; // 0 free, 1 taken, 2 taken and somebody may wait

static void enter(const x86_system *system) {
    uint32_t seen = 0;
    if (__atomic_compare_exchange_n(&lock, &seen, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) return;
    while (__atomic_exchange_n(&lock, 2, __ATOMIC_ACQUIRE)) system->wait(&lock, 2, UINT64_MAX);
}

static void leave(const x86_system *system) {
    if (__atomic_exchange_n(&lock, 0, __ATOMIC_RELEASE) == 2) system->wake(&lock, 0);
}

static Piece *fresh(const x86_system *system, size_t size) {
    if ((size_t)(supply_end - supply) < size) {
        char *more = system->map(SUPPLY);
        if (!more) return 0;
        supply = more, supply_end = more + SUPPLY;
    }
    Piece *piece = (Piece *)supply;
    supply += size;
    return piece;
}

void *pieces_take(const x86_system *system, size_t size) {
    if (size > SIZE_MAX / 2) return 0;
    size += sizeof(Piece);
    Piece *piece;
    if (size > (size_t)1 << LARGEST) {
        size = (size + PAGE - 1) & -(size_t)PAGE;
        piece = system->map(size);
    } else {
        int kind = SMALLEST;
        while ((size_t)1 << kind < size) kind++;
        size = (size_t)1 << kind;
        enter(system);
        piece = lists[kind];
        if (piece) lists[kind] = piece->next;
        else piece = fresh(system, size);
        leave(system);
    }
    if (!piece) return 0;
    piece->size = size;
    return piece + 1;
}

void pieces_give(const x86_system *system, void *memory) {
    if (!memory) return;
    Piece *piece = (Piece *)memory - 1;
    if (piece->size > (size_t)1 << LARGEST) {
        system->unmap(piece, piece->size);
        return;
    }
    int kind = __builtin_ctzll(piece->size);
    enter(system);
    piece->next = lists[kind];
    lists[kind] = piece;
    leave(system);
}
