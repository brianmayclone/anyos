/* SPDX-License-Identifier: MIT
 * Devices. FreeBSD's device_t is a small tree of PCI functions here: a bus
 * has functions as children and a bridge has the bus behind it. */
#include "glue.h"
#include <sys/bus.h>
#include <sys/kobj.h>
#include <dev/pci/pcireg.h>
#include <dev/pci/pcivar.h>
#include <linux/device.h>
#include <linux/i2c.h>
#include <linux/i2c-algo-bit.h>
#include <linux/interrupt.h>
#include <linux/kernel.h>
#include <linux/pci.h>
#include <linux/pm.h>
#include <linux/suspend.h>
#undef resource
#undef pci_save_state
#undef pci_restore_state

struct devclass { const char *name; };
struct _device {
	KOBJ_FIELDS;
	struct _device *parent, *next;
	struct devclass *class;
	char name[32];
	int unit;
	void *softc;
	struct ak_pci pci; /* of a function */
	int bus;           /* number, of a bus */
	bool sized;
	struct pci_map map[6];
	uint32_t saved[16];
	bool has_saved;
	int steps; /* taken towards sleep */
	size_t rom_bytes;
};
static struct devclass classes[16] = { { "root" }, { "pci" }, { "function" } };
static struct _device *functions, *buses;
extern struct kobj_class node_class;
static struct _device root = { .name = "root0", .class = &classes[0], .bus = -1 };
device_t root_bus = &root;

static device_t new_node(device_t parent, struct devclass *class, const char *fmt, ...)
{
	device_t dev = malloc(sizeof(*dev), M_DEVBUF, M_WAITOK | M_ZERO);
	va_list ap;
	va_start(ap, fmt);
	vsnprintf(dev->name, sizeof(dev->name), fmt, ap);
	va_end(ap);
	dev->parent = parent;
	dev->class = class;
	kobj_init((kobj_t)dev, &node_class);
	return dev;
}
const char *device_get_nameunit(device_t dev) { return dev->name; }
device_t device_get_parent(device_t dev) { return dev->parent; }
devclass_t device_get_devclass(device_t dev) { return dev->class; }
int device_get_unit(device_t dev) { return dev->unit; }
driver_t *device_get_driver(device_t dev) { return NULL; }
void device_set_softc(device_t dev, void *softc) { dev->softc = softc; }
void bus_topo_lock(void) { mtx_lock(&Giant); }
void bus_topo_unlock(void) { mtx_unlock(&Giant); }
int device_print_prettyname(device_t dev) { return printf("%s: ", dev->name); }
int device_printf(device_t dev, const char *fmt, ...)
{
	char text[400];
	va_list ap;
	va_start(ap, fmt);
	int n = vsnprintf(text, sizeof(text), fmt, ap);
	va_end(ap);
	printf("%s: %s", dev != NULL ? dev->name : "device", text);
	return n;
}
devclass_t devclass_find(const char *name)
{
	for (size_t i = 0; i < nitems(classes) && classes[i].name != NULL; i++) {
		if (strcmp(classes[i].name, name) == 0)
			return &classes[i];
	}
	return NULL;
}
devclass_t devclass_create(const char *name)
{
	devclass_t old = devclass_find(name);
	if (old != NULL)
		return old;
	for (size_t i = 0; i < nitems(classes); i++) {
		if (classes[i].name == NULL) {
			classes[i].name = name;
			return &classes[i];
		}
	}
	panic("too many device classes");
}
device_t devclass_get_device(devclass_t class, int unit) { return NULL; }
/* Children without a driver, they only carry a name. */
device_t device_add_child(device_t parent, const char *name, int unit)
{
	static int last;
	int number = unit >= 0 ? unit : __sync_fetch_and_add(&last, 1);
	device_t dev = new_node(parent, name != NULL ? devclass_create(name) : &classes[0], "%s%d",
	    name != NULL ? name : "device", number);
	dev->unit = number;
	return dev;
}
int device_delete_child(device_t parent, device_t child)
{
	kobj_delete((kobj_t)child, NULL);
	free(child, M_DEVBUF);
	return 0;
}
int bus_get_domain(device_t dev, int *domain)
{
	*domain = 0;
	return 0;
}

/* ---- configuration space ---- */

static uint32_t get(device_t dev, int reg, int width)
{
	uint32_t v;
	return ak_pci_read(&dev->pci, reg, width, &v) ? v : UINT32_MAX >> (32 - 8 * width);
}
static void set(device_t dev, int reg, uint32_t v, int width) { ak_pci_write(&dev->pci, reg, width, v); }

static uint32_t read_config(device_t bus, device_t dev, int reg, int width) { return get(dev, reg, width); }
static void write_config(device_t bus, device_t dev, int reg, uint32_t v, int width) { set(dev, reg, v, width); }
static int command(device_t dev, uint16_t clear, uint16_t bits)
{
	set(dev, PCIR_COMMAND, (get(dev, PCIR_COMMAND, 2) & ~clear) | bits, 2);
	return 0;
}
static int enable_master(device_t bus, device_t dev) { return command(dev, 0, PCIM_CMD_BUSMASTEREN); }
static int disable_master(device_t bus, device_t dev) { return command(dev, PCIM_CMD_BUSMASTEREN, 0); }
static uint16_t space_bit(int space) { return space == SYS_RES_IOPORT ? PCIM_CMD_PORTEN : PCIM_CMD_MEMEN; }
static int enable_io(device_t bus, device_t dev, int space) { return command(dev, 0, space_bit(space)); }
static int disable_io(device_t bus, device_t dev, int space) { return command(dev, space_bit(space), 0); }
static int find_cap(device_t bus, device_t dev, int id, int *reg)
{
	if ((get(dev, PCIR_STATUS, 2) & PCIM_STATUS_CAPPRESENT) == 0)
		return ENOENT;
	int at = get(dev, PCIR_CAP_PTR, 1) & ~3;
	for (int n = 0; at >= 0x40 && n < 48; n++, at = get(dev, at + PCICAP_NEXTPTR, 1) & ~3) {
		if ((int)get(dev, at + PCICAP_ID, 1) == id) {
			if (reg != NULL)
				*reg = at;
			return 0;
		}
	}
	return ENOENT;
}
static int find_extcap(device_t bus, device_t dev, int id, int *reg)
{
	if (find_cap(bus, dev, PCIY_EXPRESS, NULL) != 0)
		return ENOENT;
	int at = PCIR_EXTCAP;
	for (int n = 0; at >= PCIR_EXTCAP && n < 960; n++) {
		uint32_t head = get(dev, at, 4);
		if (head == 0 || head == UINT32_MAX)
			break;
		if (PCI_EXTCAP_ID(head) == id) {
			if (reg != NULL)
				*reg = at;
			return 0;
		}
		at = PCI_EXTCAP_NEXTPTR(head);
	}
	return ENOENT;
}
static int power_register(device_t dev, int *reg)
{
	int error = find_cap(NULL, dev, PCIY_PMG, reg);
	*reg += PCIR_POWER_STATUS;
	return error;
}
static int get_power(device_t bus, device_t dev)
{
	int reg = 0;
	return power_register(dev, &reg) ? PCI_POWERSTATE_D0 : (int)(get(dev, reg, 2) & PCIM_PSTAT_DMASK);
}
static int set_power(device_t bus, device_t dev, int state)
{
	int reg = 0;
	if (state > PCI_POWERSTATE_D3_HOT || power_register(dev, &reg))
		return EOPNOTSUPP;
	uint32_t old = get(dev, reg, 2);
	if ((int)(old & PCIM_PSTAT_DMASK) != state) {
		set(dev, reg, (old & ~(PCIM_PSTAT_DMASK | PCIM_PSTAT_PME)) | state, 2);
		ak_sleep_us(10000);
	}
	return 0;
}
const struct ak_pci *pci_function(void *device)
{
	device_t dev = device;
	return dev != NULL && dev->class == &classes[2] ? &dev->pci : NULL;
}
static int release_msi(device_t bus, device_t dev) { return 0; }
static int msi_count(device_t bus, device_t dev) { return 1; }
static int read_ivar(device_t bus, device_t dev, int which, uintptr_t *out)
{
	const struct ak_pci *p = &dev->pci;
	if (dev->class != &classes[2])
		return ENOENT;
	switch (which) {
	case PCI_IVAR_SUBVENDOR: *out = p->subsystem_vendor; break;
	case PCI_IVAR_SUBDEVICE: *out = p->subsystem_device; break;
	case PCI_IVAR_VENDOR: *out = p->vendor; break;
	case PCI_IVAR_DEVICE: *out = p->device; break;
	case PCI_IVAR_DEVID: *out = (uint32_t)p->device << 16 | p->vendor; break;
	case PCI_IVAR_CLASS: *out = p->class_code >> 16; break;
	case PCI_IVAR_SUBCLASS: *out = p->class_code >> 8 & 0xff; break;
	case PCI_IVAR_PROGIF: *out = p->class_code & 0xff; break;
	case PCI_IVAR_REVID: *out = p->revision; break;
	case PCI_IVAR_DOMAIN: *out = 0; break;
	case PCI_IVAR_BUS: *out = p->bus; break;
	case PCI_IVAR_SLOT: *out = p->slot; break;
	case PCI_IVAR_FUNCTION: *out = p->function; break;
	default: return ENOENT;
	}
	return 0;
}

/* What drivers reach through the bus above their device. */
static kobj_method_t node_methods[] = {
	KOBJMETHOD(bus_read_ivar, read_ivar),
	KOBJMETHOD(pci_read_config, read_config),
	KOBJMETHOD(pci_write_config, write_config),
	KOBJMETHOD(pci_enable_busmaster, enable_master),
	KOBJMETHOD(pci_disable_busmaster, disable_master),
	KOBJMETHOD(pci_enable_io, enable_io),
	KOBJMETHOD(pci_disable_io, disable_io),
	KOBJMETHOD(pci_find_cap, find_cap),
	KOBJMETHOD(pci_find_extcap, find_extcap),
	KOBJMETHOD(pci_get_powerstate, get_power),
	KOBJMETHOD(pci_set_powerstate, set_power),
	KOBJMETHOD(pci_release_msi, release_msi),
	KOBJMETHOD(pci_msi_count, msi_count),
	KOBJMETHOD_END
};
struct kobj_class node_class = { .name = "node", .methods = node_methods, .size = sizeof(struct _device) };

bool is_pci_device(device_t dev) { return dev != NULL && dev->class == &classes[2]; }
static void size_bars(device_t dev)
{
	if (dev->sized)
		return;
	dev->sized = true;
	ak_pci_bars(&dev->pci);
	for (int i = 0; i < 6; i++) {
		dev->map[i].pm_value = dev->pci.bar[i].address;
		dev->map[i].pm_size = dev->pci.bar[i].bytes;
		dev->map[i].pm_reg = PCIR_BAR(i);
	}
}
/* Only memory, no ports. */
struct pci_map *pci_find_bar(device_t dev, int reg)
{
	unsigned i = (reg - PCIR_BARS) / 4;
	size_bars(dev);
	return i < 6 && dev->map[i].pm_value != 0 ? &dev->map[i] : NULL;
}
unsigned long pci_resource_start(struct pci_dev *pdev, int bar)
{
	struct pci_map *m = pci_find_bar(pdev->dev.bsddev, PCIR_BAR(bar));
	return m != NULL ? m->pm_value : 0;
}
unsigned long pci_resource_len(struct pci_dev *pdev, int bar)
{
	struct pci_map *m = pci_find_bar(pdev->dev.bsddev, PCIR_BAR(bar));
	return m != NULL ? m->pm_size : 0;
}
void pci_save_state(device_t dev)
{
	for (int i = 0; i < 16; i++)
		dev->saved[i] = get(dev, i * 4, 4);
	dev->has_saved = true;
}
void pci_restore_state(device_t dev)
{
	/* The command register comes last, it turns decoding on. */
	for (int i = 15; dev->has_saved && i >= 1; i--) {
		if (get(dev, i * 4, 4) != dev->saved[i])
			set(dev, i * 4, dev->saved[i], 4);
	}
}
int pci_get_max_payload(device_t dev)
{
	int cap;
	if (find_cap(NULL, dev, PCIY_EXPRESS, &cap) != 0)
		return 0;
	return 128 << ((get(dev, cap + PCIER_DEVICE_CTL, 2) & PCIEM_CTL_MAX_PAYLOAD) >> 5);
}
int pci_set_max_read_req(device_t dev, int bytes)
{
	int cap;
	if (find_cap(NULL, dev, PCIY_EXPRESS, &cap) != 0)
		return 0;
	int code = fls(MIN(MAX(bytes, 128), 4096)) - 8;
	uint32_t v = get(dev, cap + PCIER_DEVICE_CTL, 2) & ~PCIEM_CTL_MAX_READ_REQUEST;
	set(dev, cap + PCIER_DEVICE_CTL, v | code << 12, 2);
	return 128 << code;
}
bool pci_device_is_present(struct pci_dev *pdev)
{
	return get(pdev->dev.bsddev, PCIR_VENDOR, 2) == pdev->vendor;
}
/* The firmware image of a card. Its register stays enabled only meanwhile. */
void *linuxkpi_pci_map_rom(struct pci_dev *pdev, size_t *bytes)
{
	device_t dev = pdev->dev.bsddev;
	uint32_t old = get(dev, PCIR_BIOS, 4);
	uint64_t address = old & PCIM_BIOS_ADDR_MASK;
	if (address == 0)
		return NULL;
	set(dev, PCIR_BIOS, PCIM_BIOS_ADDR_MASK, 4);
	uint32_t mask = get(dev, PCIR_BIOS, 4) & PCIM_BIOS_ADDR_MASK;
	set(dev, PCIR_BIOS, address | PCIM_BIOS_ENABLE, 4);
	*bytes = -mask;
	/* Firmware that gave it no address leaves the value of this very test. */
	const volatile uint8_t *rom = mask != 0 && address != mask ? ak_map_range(address, *bytes, AK_UNCACHED) : NULL;
	if (rom != NULL && (rom[0] != 0x55 || rom[1] != 0xaa)) {
		ak_unmap((void *)rom, *bytes);
		rom = NULL;
	}
	if (rom == NULL)
		set(dev, PCIR_BIOS, old, 4);
	dev->rom_bytes = *bytes;
	return (void *)rom;
}
void linuxkpi_pci_unmap_rom(struct pci_dev *pdev, void *rom)
{
	device_t dev = pdev->dev.bsddev;
	ak_unmap(rom, dev->rom_bytes);
	set(dev, PCIR_BIOS, get(dev, PCIR_BIOS, 4) & ~PCIM_BIOS_ENABLE, 4);
}

/* ---- Linux devices ---- */

static void release_pci_dev(struct device *dev)
{
	struct pci_dev *pdev = to_pci_dev(dev);
	kfree(pdev->path_name);
	free(pdev->bus, M_DEVBUF);
	free(pdev, M_DEVBUF);
}
struct pci_dev *lkpinew_pci_dev(device_t dev)
{
	const struct ak_pci *p = &dev->pci;
	struct pci_dev *pdev = malloc(sizeof(*pdev), M_DEVBUF, M_WAITOK | M_ZERO);
	int msi = 0;
	pdev->dev.bsddev = dev;
	pdev->dev.parent = &linux_root_device;
	pdev->dev.release = release_pci_dev;
	pdev->dev.dma_priv = dev; /* only has to be set, addresses are physical */
	pdev->dev.irq = LINUX_IRQ_INVALID;
	pdev->vendor = p->vendor;
	pdev->device = p->device;
	pdev->subsystem_vendor = p->subsystem_vendor;
	pdev->subsystem_device = p->subsystem_device;
	pdev->class = p->class_code >> 16; /* as FreeBSD fills it in */
	pdev->revision = p->revision;
	pdev->devfn = PCI_DEVFN(p->slot, p->function);
	pdev->path_name = kasprintf(GFP_KERNEL, "0000:%02x:%02x.%d", p->bus, p->slot, p->function);
	pdev->bus = malloc(sizeof(*pdev->bus), M_DEVBUF, M_WAITOK | M_ZERO);
	pdev->bus->number = p->bus;
	pdev->bus->self = is_pci_device(dev->parent->parent) ? pdev : NULL;
	find_cap(NULL, dev, PCIY_MSI, &msi);
	pdev->msi_cap = msi;
	TAILQ_INIT(&pdev->mmio);
	spin_lock_init(&pdev->pcie_cap_lock);
	spin_lock_init(&pdev->dev.devres_lock);
	INIT_LIST_HEAD(&pdev->dev.devres_head);
	INIT_LIST_HEAD(&pdev->dev.irqents);
	INIT_LIST_HEAD(&pdev->links);
	if (kobject_init_and_add(&pdev->dev.kobj, &linux_dev_ktype, &linux_root_device.kobj, dev->name) != 0) {
		release_pci_dev(&pdev->dev);
		return NULL;
	}
	return pdev;
}
struct pci_dev *lkpi_pci_get_base_class(unsigned base, struct pci_dev *from)
{
	device_t dev = from != NULL ? from->dev.bsddev->next : functions;
	pci_dev_put(from);
	while (dev != NULL && dev->pci.class_code >> 16 != base)
		dev = dev->next;
	return dev != NULL ? lkpinew_pci_dev(dev) : NULL;
}
struct pci_dev *lkpi_pci_get_domain_bus_and_slot(int domain, unsigned bus, unsigned devfn)
{
	for (device_t dev = functions; dev != NULL && domain == 0; dev = dev->next) {
		if (dev->pci.bus == bus && PCI_DEVFN(dev->pci.slot, dev->pci.function) == devfn)
			return lkpinew_pci_dev(dev);
	}
	return NULL;
}
struct pci_dev *lkpi_pci_get_class(unsigned class, struct pci_dev *from)
{
	device_t dev = from != NULL ? from->dev.bsddev->next : functions;
	pci_dev_put(from);
	while (dev != NULL && dev->pci.class_code >> 8 != class >> 8)
		dev = dev->next;
	return dev != NULL ? lkpinew_pci_dev(dev) : NULL;
}
device_t pci_find_device(uint16_t vendor, uint16_t device)
{
	device_t dev = functions;
	while (dev != NULL && (dev->pci.vendor != vendor || dev->pci.device != device))
		dev = dev->next;
	return dev;
}
void *linuxkpi_pci_iomap_range(struct pci_dev *pdev, int bar, unsigned long offset, unsigned long most)
{
	unsigned long start = pci_resource_start(pdev, bar), bytes = pci_resource_len(pdev, bar);
	if (start == 0 || offset >= bytes)
		return NULL;
	bytes -= offset;
	if (most != 0 && most < bytes)
		bytes = most;
	unsigned long skip = offset % PAGE_SIZE;
	char *p = _ioremap_attr(start + offset - skip, round_page(bytes + skip), VM_MEMATTR_UNCACHEABLE);
	return p != NULL ? p + skip : NULL;
}
void linuxkpi_pci_iounmap(struct pci_dev *pdev, void *p) { iounmap((void *)trunc_page((uintptr_t)p)); }
static const struct pci_device_id *match(const struct pci_driver *driver, const struct ak_pci *p)
{
	for (const struct pci_device_id *id = driver->id_table; id->vendor != 0; id++) {
		if (id->vendor == p->vendor &&
		    (id->device == PCI_ANY_ID || id->device == p->device) &&
		    (id->subvendor == PCI_ANY_ID || id->subvendor == p->subsystem_vendor) &&
		    (id->subdevice == PCI_ANY_ID || id->subdevice == p->subsystem_device) &&
		    ((id->class ^ p->class_code) & id->class_mask) == 0)
			return id;
	}
	return NULL;
}
/* Drivers register while other parts of the module still start. They get their
 * devices after all of them. */
static struct pci_driver *waiting[8];
static bool started;
static void probe_devices(struct pci_driver *driver);

int linux_pci_register_driver(struct pci_driver *driver)
{
	for (size_t i = 0; !started && i < nitems(waiting); i++) {
		if (waiting[i] == NULL) {
			waiting[i] = driver;
			return 0;
		}
	}
	probe_devices(driver);
	return 0;
}
void bus_probe(void)
{
	started = true;
	for (size_t i = 0; i < nitems(waiting) && waiting[i] != NULL; i++)
		probe_devices(waiting[i]);
}
/* ---- sleep without power ---- */

/* All steps of Linux up to the point where its kernel would switch off. */
static int suspend_card(void *context)
{
	struct pci_dev *pdev = context;
	const struct dev_pm_ops *pm = pdev->pdrv->driver.pm;
	int (*const steps[])(struct device *) = { pm->prepare, pm->suspend, pm->suspend_late, pm->suspend_noirq };
	linux_set_current(curthread);
	pm_suspend_target_state = PM_SUSPEND_MEM;
	for (pdev->dev.bsddev->steps = 0; pdev->dev.bsddev->steps < (int)nitems(steps); pdev->dev.bsddev->steps++) {
		int step = pdev->dev.bsddev->steps;
		int error = steps[step] != NULL ? steps[step](&pdev->dev) : 0;
		if (error != 0) {
			printf("%s: step %d to suspend %s failed with %d\n", pdev->pdrv->name, step, pdev->path_name, error);
			return error;
		}
	}
	return 0;
}
/* Only what was suspended is resumed. A step that failed took itself back. */
static void resume_card(void *context)
{
	struct pci_dev *pdev = context;
	const struct dev_pm_ops *pm = pdev->pdrv->driver.pm;
	int (*const steps[])(struct device *) = { NULL, pm->resume, pm->resume_early, NULL };
	int done = pdev->dev.bsddev->steps;
	linux_set_current(curthread);
	for (int step = done - 1; step >= 0; step--) {
		int error = steps[step] != NULL ? steps[step](&pdev->dev) : 0;
		if (error != 0)
			printf("%s: step %d to resume %s failed with %d\n", pdev->pdrv->name, step, pdev->path_name, error);
	}
	if (done > 0 && pm->complete != NULL)
		(pm->complete)(&pdev->dev); /* not the macro */
	pm_suspend_target_state = PM_SUSPEND_ON;
	printf("%s: %s is back\n", pdev->pdrv->name, pdev->path_name);
}

static void probe_devices(struct pci_driver *driver)
{
	int count = 0;
	for (device_t dev = functions; dev != NULL; dev = dev->next) {
		const struct pci_device_id *id = match(driver, &dev->pci);
		if (id == NULL || dev->softc != NULL)
			continue;
		struct pci_dev *pdev = lkpinew_pci_dev(dev);
		if (pdev == NULL)
			continue;
		size_bars(dev);
		pdev->pdrv = driver;
		dev->softc = pdev;
		printf("%s: device %04x:%04x at %s\n", driver->name, pdev->vendor, pdev->device, pdev->path_name);
		int error = driver->probe(pdev, id);
		if (error != 0) {
			printf("%s: start of %s failed with %d\n", driver->name, pdev->path_name, error);
			dev->softc = NULL;
			lkpi_devres_release_free_list(&pdev->dev);
			pci_dev_put(pdev);
			continue;
		}
		if (driver->driver.pm != NULL && driver->driver.pm->suspend != NULL && driver->driver.pm->resume != NULL)
			ak_power(&dev->pci, suspend_card, resume_card, pdev);
		count++;
	}
	printf("%s: %d devices\n", driver->name, count);
}
void linux_pci_unregister_driver(struct pci_driver *driver)
{
	for (device_t dev = functions; dev != NULL; dev = dev->next) {
		struct pci_dev *pdev = dev->softc;
		if (pdev != NULL && pdev->pdrv == driver) {
			ak_power(&dev->pci, NULL, NULL, NULL);
			driver->remove(pdev);
			dev->softc = NULL;
			lkpi_devres_release_free_list(&pdev->dev);
			pci_dev_put(pdev);
		}
	}
}

void bus_remove(void)
{
	for (size_t i = 0; i < nitems(waiting) && waiting[i] != NULL; i++)
		linux_pci_unregister_driver(waiting[i]);
}

/* ---- interrupts ----
 * The real handler only wakes a thread, which calls the driver. */

#define FIRST_IRQ 256
static struct irq {
	struct ak_pci pci;
	struct ak_semaphore *raised;
	struct sx busy; /* held while the driver's handler runs */
	irq_handler_t handler, second;
	void *arg;
	int vector, disabled;
	bool used, stop;
	struct thread *thread;
} irqs[16];

int _lkpi_pci_enable_msi_range(struct pci_dev *pdev, int least, int most)
{
	int count = most < least ? -EINVAL : pci_alloc_irq_vectors(pdev, least, most, PCI_IRQ_MSI);
	return count < 0 ? count : 0;
}
int pci_alloc_irq_vectors(struct pci_dev *pdev, int least, int most, unsigned flags)
{
	if (least > 1 || (flags & (PCI_IRQ_MSI | PCI_IRQ_MSIX)) == 0)
		return -ENOSPC;
	for (size_t i = 0; i < nitems(irqs); i++) {
		if (__sync_bool_compare_and_swap(&irqs[i].used, false, true)) {
			irqs[i].pci = pdev->dev.bsddev->pci;
			pdev->irq = pdev->dev.irq = pdev->dev.irq_start = FIRST_IRQ + i;
			pdev->dev.irq_end = pdev->irq + 1;
			pdev->msi_enabled = true;
			return 1;
		}
	}
	return -ENOSPC;
}
static struct irq *irq_of(unsigned number)
{
	return number >= FIRST_IRQ && number < FIRST_IRQ + nitems(irqs) ? &irqs[number - FIRST_IRQ] : NULL;
}
static void raise_irq(void *arg) { ak_up(((struct irq *)arg)->raised); }
static void irq_thread(void *arg)
{
	struct irq *q = arg;
	int number = FIRST_IRQ + (q - irqs);
	while (!q->stop) {
		ak_down(q->raised, AK_FOREVER);
		while (ak_try_down(q->raised))
			;
		sx_xlock(&q->busy);
		if (!q->stop && q->disabled == 0 && q->handler(number, q->arg) == IRQ_WAKE_THREAD &&
		    q->second != NULL)
			q->second(number, q->arg);
		sx_xunlock(&q->busy);
	}
	q->thread = NULL;
}
int lkpi_request_irq(struct device *dev, unsigned number, irq_handler_t handler, irq_handler_t second,
    unsigned long flags, const char *name, void *arg)
{
	struct irq *q = irq_of(number);
	if (q == NULL || q->thread != NULL)
		return -ENXIO;
	q->handler = handler;
	q->second = second;
	q->arg = arg;
	q->stop = false;
	q->disabled = 0;
	if (q->raised == NULL)
		q->raised = ak_semaphore_new(0);
	sx_init(&q->busy, "irq");
	q->thread = thread_new(name);
	if (q->thread == NULL || !thread_start(q->thread, irq_thread, q))
		return -ENOMEM;
	q->vector = ak_irq_open(&q->pci, raise_irq, q);
	if (q->vector == 0) {
		q->stop = true;
		ak_up(q->raised);
		return -ENXIO;
	}
	return 0;
}
void lkpi_disable_irq(unsigned number)
{
	struct irq *q = irq_of(number);
	if (q == NULL)
		return;
	__sync_fetch_and_add(&q->disabled, 1);
	if (q->thread != NULL && q->thread != curthread) { /* wait for the handler */
		sx_xlock(&q->busy);
		sx_xunlock(&q->busy);
	}
}
/* Waits until a running handler is done. */
void _intr_drain(int number)
{
	struct irq *q = irq_of(number);
	if (q != NULL && q->thread != NULL && q->thread != curthread) {
		sx_xlock(&q->busy);
		sx_xunlock(&q->busy);
	}
}
int lkpi_enable_irq(unsigned number)
{
	struct irq *q = irq_of(number);
	if (q == NULL)
		return -EINVAL;
	/* One may have been missed meanwhile. */
	if (__sync_sub_and_fetch(&q->disabled, 1) == 0 && q->raised != NULL)
		ak_up(q->raised);
	return 0;
}
void lkpi_free_irq(unsigned number, void *arg)
{
	struct irq *q = irq_of(number);
	if (q == NULL || q->thread == NULL)
		return;
	ak_irq_close(&q->pci, q->vector);
	q->stop = true;
	ak_up(q->raised);
	while (*(struct thread *volatile *)&q->thread != NULL)
		ak_sleep_us(1000);
}

/* ---- I2C ---- */

int lkpi_i2c_add_adapter(struct i2c_adapter *adapter) { return 0; }
int lkpi_i2c_del_adapter(struct i2c_adapter *adapter) { return 0; }
int lkpi_i2c_bit_add_bus(struct i2c_adapter *adapter) { return 0; }

/* Both lines are open drain: 1 lets go, a slow device may hold the clock. */
static bool clock(struct i2c_algo_bit_data *b, int level)
{
	b->setscl(b->data, level);
	ak_spin_us(MAX(b->udelay, 1));
	for (int n = 0; level && b->getscl != NULL && !b->getscl(b->data); n++) {
		if (n == 2000)
			return false;
		ak_spin_us(5);
	}
	return true;
}
static void data(struct i2c_algo_bit_data *b, int level)
{
	b->setsda(b->data, level);
	ak_spin_us(MAX(b->udelay, 1));
}
static bool start(struct i2c_algo_bit_data *b)
{
	data(b, 1);
	bool ok = clock(b, 1);
	data(b, 0);
	clock(b, 0);
	return ok;
}
static void stop(struct i2c_algo_bit_data *b)
{
	data(b, 0);
	clock(b, 1);
	data(b, 1);
}
static bool put(struct i2c_algo_bit_data *b, uint8_t v)
{
	for (int i = 7; i >= 0; i--) {
		data(b, v >> i & 1);
		if (!clock(b, 1))
			return false;
		clock(b, 0);
	}
	data(b, 1);
	bool ok = clock(b, 1) && !b->getsda(b->data);
	clock(b, 0);
	return ok;
}
static bool take(struct i2c_algo_bit_data *b, uint8_t *v, bool more)
{
	uint8_t got = 0;
	data(b, 1);
	for (int i = 0; i < 8; i++) {
		if (!clock(b, 1))
			return false;
		got = got << 1 | (b->getsda(b->data) != 0);
		clock(b, 0);
	}
	data(b, !more);
	bool ok = clock(b, 1);
	clock(b, 0);
	data(b, 1);
	*v = got;
	return ok;
}
int lkpi_i2cbb_transfer(struct i2c_adapter *adapter, struct i2c_msg *msgs, int count)
{
	struct i2c_algo_bit_data *b = adapter->algo_data;
	int error = b->pre_xfer != NULL ? b->pre_xfer(adapter) : 0;
	if (error != 0)
		return error;
	bool ok = true;
	for (int i = 0; ok && i < count; i++) {
		struct i2c_msg *m = &msgs[i];
		bool read = m->flags & I2C_M_RD;
		if ((m->flags & I2C_M_NOSTART) == 0)
			ok = start(b) && put(b, m->addr << 1 | read);
		for (int n = 0; ok && n < m->len; n++)
			ok = read ? take(b, &m->buf[n], n + 1 < m->len) : put(b, m->buf[n]);
	}
	stop(b);
	if (b->post_xfer != NULL)
		b->post_xfer(adapter);
	return ok ? count : -EIO;
}

/* ---- start ---- */

static device_t bus_node(int number)
{
	for (device_t bus = buses; bus != NULL; bus = bus->next) {
		if (bus->bus == number)
			return bus;
	}
	device_t bus = new_node(&root, &classes[1], "pci%d", number);
	bus->bus = bus->unit = number;
	bus->next = buses;
	buses = bus;
	return bus;
}
void bus_start(void)
{
	kobj_init((kobj_t)&root, &node_class);
	struct ak_pci p;
	device_t *end = &functions;
	for (unsigned i = 0; ak_pci_at(i, &p); i++) {
		device_t dev = new_node(bus_node(p.bus), &classes[2], "pci%d.%d.%d", p.bus, p.slot, p.function);
		dev->pci = p;
		*end = dev;
		end = &dev->next;
		if (p.class_code >> 8 == 0x0604) {
			int behind = get(dev, PCIR_SECBUS_1, 1);
			if (behind > p.bus)
				bus_node(behind)->parent = dev;
		}
	}
}
