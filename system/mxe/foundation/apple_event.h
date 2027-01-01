// Private storage shared by Foundation and CoreServices. A handle points
// to the first field of its block. An extracted descriptor owns a new block.
#pragma once
#include <stdlib.h>
#include <string.h>

#pragma pack(push, 2)
typedef struct AEDesc { uint32_t type; void **data; } Descriptor;
#pragma pack(pop)
typedef struct { void *bytes; size_t length; char room[]; } AEBlock;

static inline AEBlock *aeBlock(const Descriptor *d) { return d ? (AEBlock *)d->data : NULL; }
static inline AEBlock *aeCopy(const void *bytes, size_t length) {
    if (length > SIZE_MAX - sizeof(AEBlock)) return NULL;
    AEBlock *b = malloc(sizeof *b + length);
    if (b) {
        b->bytes = b->room;
        b->length = length;
        if (length) memcpy(b->room, bytes, length);
    }
    return b;
}

// The index precedes the payloads. Offsets are relative to the beginning
// of the collection so a copied list never points back into its event.
typedef struct { uint32_t eventClass, eventID; size_t count; } AECollection;
typedef struct { uint32_t key, type; size_t offset, length; } AEItem;
