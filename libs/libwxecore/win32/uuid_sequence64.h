// SPDX-License-Identifier: MIT
// UUIDv1 with a random multicast node. Never advertise a hardware address.
// FILETIME and UUID timestamps both count 100 ns ticks. The UUID epoch
// precedes the Windows epoch by 6653 days.
DISPATCH_IMPORT void GetSystemTimeAsFileTime(int64_t *);

u32 WIN(UuidCreateSequential, 4) UuidCreateSequential(void *out) {
    static uint64_t tail, last;
    if (!out) return INVALID;
    uint64_t node = __atomic_load_n(&tail, __ATOMIC_ACQUIRE);
    if (!node) {
        uint8_t seed[16];
        if (CoCreateGuid(seed)) return 1739; // RPC_S_UUID_NO_ADDRESS
        seed[10] |= 1; // multicast bit in the first node octet
        uint64_t candidate;
        __builtin_memcpy(&candidate, seed + 8, 8); // includes RFC variant bits
        if (__atomic_compare_exchange_n(&tail, &node, candidate, 0,
                                         __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            node = candidate;
    }
    int64_t filetime;
    GetSystemTimeAsFileTime(&filetime);
    const uint64_t now = (uint64_t)filetime + 5748192000000000ULL;
    uint64_t previous = __atomic_load_n(&last, __ATOMIC_RELAXED), ticks;
    do {
        ticks = now > previous ? now : previous + 1;
    } while (!__atomic_compare_exchange_n(&last, &previous, ticks, 0,
                                          __ATOMIC_RELAXED, __ATOMIC_RELAXED));
    uint64_t time = (ticks & 0x0fffffffffffffffULL) | 0x1000000000000000ULL;
    __builtin_memcpy(out, &time, 8);
    __builtin_memcpy((uint8_t *)out + 8, &node, 8);
    return 1824; // RPC_S_UUID_LOCAL_ONLY
}
