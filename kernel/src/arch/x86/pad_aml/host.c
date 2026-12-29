// Freestanding uACPI services used by the reduced-hardware AML worker.
#include <uacpi/kernel_api.h>
#include <stdbool.h>
#include <stdint.h>

extern bool anyos_aml_pci_access(uint8_t bus, uint8_t device, uint8_t function,
                                 uint16_t offset, uint8_t width,
                                 bool write, uint32_t *value);

static inline void relax(void) { __asm__ volatile("pause" ::: "memory"); }

uacpi_interrupt_state uacpi_kernel_disable_interrupts(void)
{
    unsigned long flags;
    __asm__ volatile("pushfq; popq %0; cli" : "=r"(flags) :: "memory");
    return flags;
}

void uacpi_kernel_restore_interrupts(uacpi_interrupt_state flags)
{
    if (flags & (1UL << 9))
        __asm__ volatile("sti" ::: "memory");
}

struct counter { uint32_t units; };

static struct counter *counter_create(uint32_t units)
{
    struct counter *counter = uacpi_kernel_alloc(sizeof(*counter));
    if (counter)
        counter->units = units;
    return counter;
}

uacpi_handle uacpi_kernel_create_semaphore(uacpi_u32 units)
{
    return counter_create(units);
}

void uacpi_kernel_free_semaphore(uacpi_handle handle)
{
    uacpi_kernel_free(handle);
}

static bool counter_take(struct counter *counter)
{
    uint32_t old = __atomic_load_n(&counter->units, __ATOMIC_RELAXED);
    while (old) {
        if (__atomic_compare_exchange_n(&counter->units, &old, old - 1,
                                        true, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return true;
    }
    return false;
}

uacpi_status uacpi_kernel_wait_for_semaphore(uacpi_handle handle, uacpi_u16 timeout)
{
    struct counter *counter = handle;
    uint64_t start = uacpi_kernel_get_nanoseconds_since_boot();
    do {
        if (counter_take(counter))
            return UACPI_STATUS_OK;
        if (timeout == 0)
            break;
        uacpi_kernel_sleep(1);
    } while (timeout == UINT16_MAX ||
             uacpi_kernel_get_nanoseconds_since_boot() - start < (uint64_t)timeout * 1000000);
    return UACPI_STATUS_TIMEOUT;
}

void uacpi_kernel_signal_semaphore(uacpi_handle handle)
{
    struct counter *counter = handle;
    uint32_t old = __atomic_load_n(&counter->units, __ATOMIC_RELAXED);
    while (old != UINT32_MAX) {
        if (__atomic_compare_exchange_n(&counter->units, &old, old + 1,
                                        true, __ATOMIC_RELEASE, __ATOMIC_RELAXED))
            return;
    }
}

uacpi_handle uacpi_kernel_create_spinlock(void)
{
    return counter_create(1);
}

void uacpi_kernel_free_spinlock(uacpi_handle handle)
{
    uacpi_kernel_free(handle);
}

uacpi_cpu_flags uacpi_kernel_lock_spinlock(uacpi_handle handle)
{
    uacpi_cpu_flags flags = uacpi_kernel_disable_interrupts();
    while (!counter_take(handle))
        relax();
    return flags;
}

void uacpi_kernel_unlock_spinlock(uacpi_handle handle, uacpi_cpu_flags flags)
{
    struct counter *counter = handle;
    __atomic_store_n(&counter->units, 1, __ATOMIC_RELEASE);
    uacpi_kernel_restore_interrupts(flags);
}

// SystemIO mappings retain bounds. PCI config ports are reserved for the
// kernel's serialized PCI API, even if AML declares a SystemIO region there.
struct io_range { uint16_t base; uint32_t len; };

uacpi_status uacpi_kernel_io_map(uacpi_io_addr base, uacpi_size len, uacpi_handle *out)
{
    if (!out || !len || base > UINT16_MAX || len > 65536 - base)
        return UACPI_STATUS_INVALID_ARGUMENT;
    if (base < 0xd00 && base + len > 0xcf8)
        return UACPI_STATUS_DENIED;
    struct io_range *range = uacpi_kernel_alloc(sizeof(*range));
    if (!range)
        return UACPI_STATUS_OUT_OF_MEMORY;
    range->base = base;
    range->len = len;
    *out = range;
    return UACPI_STATUS_OK;
}

void uacpi_kernel_io_unmap(uacpi_handle range)
{
    uacpi_kernel_free(range);
}

#define IO_ACCESS(bits, type, suffix, constraint) \
uacpi_status uacpi_kernel_io_read##bits(uacpi_handle handle, uacpi_size offset, type *value) \
{ \
    struct io_range *range = handle; \
    if (!range || !value || offset > range->len || sizeof(type) > range->len - offset) \
        return UACPI_STATUS_INVALID_ARGUMENT; \
    uint16_t port = range->base + offset; \
    __asm__ volatile("in" suffix " %w1, %0" : "=" constraint (*value) : "Nd"(port) : "memory"); \
    return UACPI_STATUS_OK; \
} \
uacpi_status uacpi_kernel_io_write##bits(uacpi_handle handle, uacpi_size offset, type value) \
{ \
    struct io_range *range = handle; \
    if (!range || offset > range->len || sizeof(type) > range->len - offset) \
        return UACPI_STATUS_INVALID_ARGUMENT; \
    uint16_t port = range->base + offset; \
    __asm__ volatile("out" suffix " %0, %w1" :: constraint (value), "Nd"(port) : "memory"); \
    return UACPI_STATUS_OK; \
}
IO_ACCESS(8, uacpi_u8, "b", "a")
IO_ACCESS(16, uacpi_u16, "w", "a")
IO_ACCESS(32, uacpi_u32, "l", "a")
#undef IO_ACCESS

// A context encodes the bus, device and function, leaving zero invalid.
uacpi_status uacpi_kernel_pci_device_open(uacpi_pci_address address, uacpi_handle *out)
{
    if (!out || address.device >= 32 || address.function >= 8)
        return UACPI_STATUS_INVALID_ARGUMENT;
    if (address.segment)
        return UACPI_STATUS_NOT_FOUND;
    uint32_t vendor;
    if (!anyos_aml_pci_access(address.bus, address.device, address.function, 0, 2, false, &vendor))
        return UACPI_STATUS_INTERNAL_ERROR;
    if (vendor == 0xffff)
        return UACPI_STATUS_NOT_FOUND;
    *out = (void *)(uintptr_t)(1 + ((address.bus << 8) | (address.device << 3) | address.function));
    return UACPI_STATUS_OK;
}

void uacpi_kernel_pci_device_close(uacpi_handle device)
{
    (void)device;
}

static uacpi_status pci_access(uacpi_handle device, uacpi_size offset,
                              uint8_t width, bool write, uint32_t *value)
{
    uintptr_t encoded = (uintptr_t)device;
    if (!encoded || encoded > 65536 || offset >= 4096 ||
        width > 4096 - offset || offset % width)
        return UACPI_STATUS_INVALID_ARGUMENT;
    uint32_t address = encoded - 1;
    if (!anyos_aml_pci_access(address >> 8, (address >> 3) & 31, address & 7,
                             offset, width, write, value))
        return UACPI_STATUS_UNIMPLEMENTED;
    return UACPI_STATUS_OK;
}

#define PCI_ACCESS(bits, type) \
uacpi_status uacpi_kernel_pci_read##bits(uacpi_handle dev, uacpi_size offset, type *value) \
{ \
    if (!value) return UACPI_STATUS_INVALID_ARGUMENT; \
    uint32_t raw; \
    uacpi_status ret = pci_access(dev, offset, sizeof(type), false, &raw); \
    if (ret == UACPI_STATUS_OK) *value = raw; \
    return ret; \
} \
uacpi_status uacpi_kernel_pci_write##bits(uacpi_handle dev, uacpi_size offset, type value) \
{ \
    uint32_t raw = value; \
    return pci_access(dev, offset, sizeof(type), true, &raw); \
}
PCI_ACCESS(8, uacpi_u8)
PCI_ACCESS(16, uacpi_u16)
PCI_ACCESS(32, uacpi_u32)
#undef PCI_ACCESS

uacpi_status uacpi_kernel_handle_firmware_request(uacpi_firmware_request *request)
{
    if (request->type == UACPI_FIRMWARE_REQUEST_TYPE_FATAL) {
        uacpi_kernel_log(UACPI_LOG_ERROR, "AML requested a fatal firmware action");
        return UACPI_STATUS_DENIED;
    }
    return UACPI_STATUS_OK;
}

// The event interrupt (SCI) is remembered during table loading and connected
// when anyOS takes the events over. Its routine only queues work.
static uacpi_interrupt_handler sci_handler;
static uacpi_handle sci_context;
uacpi_status uacpi_kernel_install_interrupt_handler(uacpi_u32 irq,
    uacpi_interrupt_handler handler, uacpi_handle ctx, uacpi_handle *out)
{
    (void)irq;
    sci_context = ctx;
    __atomic_store_n(&sci_handler, handler, __ATOMIC_RELEASE);
    *out = (void *)1;
    return UACPI_STATUS_OK;
}
uacpi_status uacpi_kernel_uninstall_interrupt_handler(uacpi_interrupt_handler handler,
                                                       uacpi_handle handle)
{
    (void)handler; (void)handle;
    __atomic_store_n(&sci_handler, NULL, __ATOMIC_RELEASE);
    return UACPI_STATUS_OK;
}
/* Zero if nobody knew what the interrupt was about */
uint32_t anyos_sci(void)
{
    uacpi_interrupt_handler run = __atomic_load_n(&sci_handler, __ATOMIC_ACQUIRE);
    return run && run(sci_context) != UACPI_INTERRUPT_NOT_HANDLED;
}

// Work waits for the power worker, the only user of the namespace. During
// discovery the thread that loads the tables runs it at the end.
#define WORK 64
extern void anyos_power_wake(void);
static struct { uacpi_work_handler run; uacpi_handle ctx; } work[WORK];
static uint32_t work_head, work_tail, work_running;
static struct counter work_lock = {1};
uacpi_handle uacpi_kernel_create_work_item(void) { return (void *)1; }
void uacpi_kernel_free_work_item(uacpi_handle item) { (void)item; }
void uacpi_kernel_schedule_work(uacpi_work_type type, uacpi_handle item,
                                uacpi_work_handler handler, uacpi_handle ctx)
{
    (void)type; (void)item;
    uacpi_cpu_flags flags = uacpi_kernel_lock_spinlock(&work_lock);
    bool full = work_tail - work_head == WORK;
    if (!full) {
        work[work_tail % WORK].run = handler;
        work[work_tail % WORK].ctx = ctx;
        ++work_tail;
    }
    uacpi_kernel_unlock_spinlock(&work_lock, flags);
    if (full) uacpi_kernel_log(UACPI_LOG_ERROR, "ACPI: too many events, one lost");
    anyos_power_wake();
}
uint32_t anyos_run_work(void)
{
    uint32_t count = 0;
    for (;;) {
        uacpi_work_handler run = NULL;
        uacpi_handle ctx = NULL;
        uacpi_cpu_flags flags = uacpi_kernel_lock_spinlock(&work_lock);
        if (work_head != work_tail) {
            run = work[work_head % WORK].run;
            ctx = work[work_head % WORK].ctx;
            ++work_head;
        }
        uacpi_kernel_unlock_spinlock(&work_lock, flags);
        if (!run) return count;
        __atomic_add_fetch(&work_running, 1, __ATOMIC_ACQ_REL);
        run(ctx);
        __atomic_sub_fetch(&work_running, 1, __ATOMIC_RELEASE);
        ++count;
    }
}
uacpi_status uacpi_kernel_wait_for_work_completion(void)
{
    // Called by the thread that runs the work, so nobody else would do it.
    anyos_run_work();
    return UACPI_STATUS_OK;
}
