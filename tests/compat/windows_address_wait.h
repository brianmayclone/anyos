// SPDX-License-Identifier: MIT
static int (*address_wait64)(const volatile void *, const void *, uintptr_t, unsigned);
static unsigned address_wait_worker(void *p) {
    unsigned match = 0;
    while (!__atomic_load_n((unsigned *)p, __ATOMIC_ACQUIRE)) {
        if (!address_wait64(p, &match, sizeof match, 3000)) return 1;
    }
    return 0;
}
static void test_address_wait64(void) {
    uintptr_t kernel = GetModuleHandleA("kernel32.dll");
    uintptr_t base = LoadLibraryA("kernelbase.dll");
    if (!kernel || !base || GetProcAddress(kernel, "WaitOnAddress") ||
        GetProcAddress(kernel, "WakeByAddressSingle") || GetProcAddress(kernel, "WakeByAddressAll") ||
        !GetProcAddress(base, "WaitOnAddress") || !GetProcAddress(base, "WakeByAddressSingle") ||
        !GetProcAddress(base, "WakeByAddressAll")) ExitProcess(2698);
    uintptr_t api = LoadLibraryA("api-ms-win-core-synch-l1-2-0.dll");
    address_wait64 = GetProcAddress(api, "WaitOnAddress");
    void (*single)(void *) = GetProcAddress(api, "WakeByAddressSingle");
    void (*all)(void *) = GetProcAddress(api, "WakeByAddressAll");
    if (!address_wait64 || !single || !all) ExitProcess(2690);
    uint64_t value = 0, match = 0, other = 1;
    for (unsigned size = 1; size <= 8; size *= 2) {
        if (!address_wait64(&value, &other, size, 0) ||
            address_wait64(&value, &match, size, 0) || GetLastError() != 1460) ExitProcess(2691);
    }
    if (address_wait64(&value, &match, 0x100000004ull, 0) || GetLastError() != 87 ||
        address_wait64(&value, &match, 4, 10) || GetLastError() != 1460) ExitProcess(2692);
    unsigned flag = 0, id, code;
    uintptr_t a = CreateThread(NULL, 0, address_wait_worker, &flag, 0, &id);
    uintptr_t b = CreateThread(NULL, 0, address_wait_worker, &flag, 0, &id);
    if (!a || !b) ExitProcess(2693);
    Sleep(30);
    __atomic_store_n(&flag, 1, __ATOMIC_RELEASE);
    single(&flag);
    if (WaitForSingleObject(a, 300) && WaitForSingleObject(b, 300)) ExitProcess(2694);
    all(&flag);
    if (WaitForSingleObject(a, 500) || WaitForSingleObject(b, 500) ||
        !GetExitCodeThread(a, &code) || code || !GetExitCodeThread(b, &code) || code ||
        !CloseHandle(a) || !CloseHandle(b)) ExitProcess(2695);
}
