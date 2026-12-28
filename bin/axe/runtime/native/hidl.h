// The parts of Android's hardware interface that are filled in by hand here.
#pragma once
#include "services.h"

#include <stddef.h>
#include <stdint.h>
#include <string>

struct hidl_text { const char *data; uint32_t size; bool owned; };
struct hidl_list { const hidl_text *data; uint32_t size; bool owned; };
struct hidl_status { int exception, code; std::string message; bool checked; };
static_assert(returned_by_address<hidl_status>);
struct hidl_memory { const int *handle; bool owned; uint64_t size; hidl_text type; };

// An object of a hardware interface with one method. It lives as long as the process.
// Android only calls methods whose table is part of a library, so it cannot be on the heap.
struct hidl_table { void *slots[3 + 48]; };
void *hidl_object(hidl_table &table, int slot, void *method);

// The sound effects of this process and the memory they share with the mixer.
void *effects_factory();
void *memory_mapper();
