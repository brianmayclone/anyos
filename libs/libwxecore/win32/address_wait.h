// SPDX-License-Identifier: MIT
// Process-local address waits. Register and recheck under the same lock as
// wakeup, so a change between the first compare and the wait cannot be lost.
// Each waiter owns an auto-reset event, including while it is being signaled.
typedef struct AddressWait {
    const volatile void *address;
    DispatchHandle event;
    struct AddressWait *next;
} AddressWait;
static AddressWait *address_waiters;
static u32 address_lock;
static void lock_addresses(void) {
    while (__atomic_exchange_n(&address_lock, 1, __ATOMIC_ACQUIRE)) Sleep(0);
}
static void unlock_addresses(void) {
    __atomic_store_n(&address_lock, 0, __ATOMIC_RELEASE);
}
static int same_value(const volatile uint8_t *address, const uint8_t *compare, u32 size) {
    for (u32 i = 0; i < size; ++i)
        if (address[i] != compare[i]) return 0;
    return 1;
}
int WIN(WaitOnAddress, 16) WaitOnAddress(const volatile void *address, const void *compare,
                                        size_t size, u32 timeout) {
    if (!address || !compare || (size != 1 && size != 2 && size != 4 && size != 8)) {
        SetLastError(87);
        return 0;
    }
    if (!same_value(address, compare, size)) return 1;
    if (!timeout) { SetLastError(1460); return 0; }
    DispatchHandle event = CreateEventW(NULL, 0, 0, NULL);
    if (!event) return 0;
    AddressWait waiter = {address, event, NULL};
    lock_addresses();
    if (!same_value(address, compare, size)) {
        unlock_addresses();
        dispatch_close(event);
        return 1;
    }
    AddressWait **link = &address_waiters;
    while (*link) link = &(*link)->next;
    *link = &waiter;
    unlock_addresses();
    u32 status = dispatch_wait(event, timeout);
    lock_addresses();
    link = &address_waiters;
    while (*link && *link != &waiter) link = &(*link)->next;
    if (*link) *link = waiter.next;
    else status = 0; // A wakeup won the race with a timeout.
    unlock_addresses();
    dispatch_close(event);
    if (status == 258) SetLastError(1460);
    return status == 0;
}
static void wake_address(const void *address, int all) {
    lock_addresses();
    AddressWait **link = &address_waiters;
    while (*link) {
        AddressWait *waiter = *link;
        if (waiter->address == address && SetEvent(waiter->event)) {
            *link = waiter->next;
            if (!all) break;
        } else {
            link = &waiter->next;
        }
    }
    unlock_addresses();
}
void WIN(WakeByAddressSingle, 4) WakeByAddressSingle(void *address) {
    wake_address(address, 0);
}
void WIN(WakeByAddressAll, 4) WakeByAddressAll(void *address) {
    wake_address(address, 1);
}
