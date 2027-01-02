// SPDX-License-Identifier: MIT
// The loader records dependency-ordered PE32 DLL callbacks at 0x9200.
// Run them only in user mode. The executable's TLS list stays at 0x9000.
typedef int (__stdcall *DllEntry)(void *, u32, void *);
typedef struct { void *base; Callback tls; DllEntry entry; } DllRecord;
_Static_assert(sizeof(DllRecord) == 12, "PE32 DLL initialization record");
// Keep the kernel startup layout intact. Run-time loads may need several
// callback records per module in the 1024-slot PE32 TLS vector.
enum { STARTUP_RECORDS = (0xa000 - 0x9200) / sizeof(DllRecord), MAX_DLL_RECORDS = 4096 };
static DllRecord extra_records[MAX_DLL_RECORDS - STARTUP_RECORDS];
static u8 no_thread_calls[MAX_DLL_RECORDS];
static u32 attached;
static DllRecord *record_at(u32 index) {
    if (index < STARTUP_RECORDS) return PTR(process_block() + 0x9200 + index * sizeof(DllRecord));
    return &extra_records[index - STARTUP_RECORDS];
}
static u32 record_count(void) {
    u32 count = 0;
    while (count < MAX_DLL_RECORDS && __atomic_load_n(&record_at(count)->base, __ATOMIC_ACQUIRE))
        ++count;
    return count;
}
