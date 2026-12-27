// SPDX-License-Identifier: MIT
// The resources of a program file as a sorted list, and a program file made
// from another one and such a list. Works on memory alone.
#pragma once
#include <stddef.h>
#include <stdint.h>

typedef struct {
    const uint16_t *text; // in upper case, NULL for a number
    uint32_t value;       // the number, or the length of the text
} ResourceKey;
typedef struct ResourceItem {
    struct ResourceItem *next;
    ResourceKey type, name;
    uint16_t language;
    uint32_t code_page, size;
    const uint8_t *data;
} ResourceItem;
typedef struct ResourceMemory ResourceMemory;
typedef struct {
    ResourceItem *first, *last;
    ResourceMemory *memory; // texts and items
} ResourceList;

enum { RESOURCES_DONE = 0, RESOURCES_NO_MEMORY = 8, RESOURCES_BAD_IMAGE = 193, RESOURCES_NO_ROOM = 1816 };

int wxe_resources_check(const uint8_t *file, size_t size); // is it a program?
// The data of the items stays in the file. Results are RESOURCES_*.
int wxe_resources_read(const uint8_t *file, size_t size, ResourceList *);
// Adds or replaces. Text and data are copied.
int wxe_resources_set(ResourceList *, ResourceKey type, ResourceKey name, uint16_t language, const void *data, uint32_t size);
int wxe_resources_remove(ResourceList *, ResourceKey type, ResourceKey name, uint16_t language); // was it there?
void wxe_resources_free(ResourceList *);
// The result is from malloc.
int wxe_resources_write(const uint8_t *file, size_t size, const ResourceList *, uint8_t **out, size_t *out_size);
