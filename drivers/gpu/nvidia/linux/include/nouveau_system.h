/* SPDX-License-Identifier: MIT
 * What nouveau expects of Linux and the shared layer does not have. The build
 * includes this before every file of nouveau. */
#pragma once
#include <linux/types.h>
#include <linux/list.h>
#include <linux/moduleparam.h>
#include <linux/mutex.h>
#include <linux/pci.h>
#include <linux/rcupdate.h>
#include <linux/refcount.h>
#include <linux/i2c.h>
#include <linux/hrtimer.h>
#include <linux/kmod.h>
#include <linux/maple_tree.h>
#include <linux/sched.h>
#include <linux/workqueue.h>

/* Module options with text cannot be set here, their default stays. */
SYSCTL_DECL(_hw_nouveau);
#undef LINUXKPI_PARAM_charp
#define LINUXKPI_PARAM_charp(name, var, perm) extern const char LINUXKPI_PARAM_DESC(name)[]

/* There are no further modules to load. */
#undef request_module
#define request_module(...) (-ENOENT)

#define PCI_VENDOR_ID_NVIDIA 0x10de
#define PCI_VENDOR_ID_NVIDIA_SGS 0x12d2

/* The same, but it refuses pictures that belong to other cards. */
#define drm_gem_ttm_dumb_map_offset drm_gem_dumb_map_offset

/* The end of what a program can address. */
#define TASK_SIZE 0x7ffffffff000ul

/* Only sharing memory with programs without copies would need this. */
#define mmu_notifier_synchronize() do { } while (0)

#define unrcu_pointer(p) ((typeof(*(p)) *)(p))

static inline void list_rotate_left(struct list_head *head)
{
	if (!list_empty(head))
		list_move_tail(head->next, head);
}

/* True with the mutex held if this was the last reference. */
static inline bool refcount_dec_and_mutex_lock(refcount_t *count, struct mutex *lock)
{
	int now = atomic_read(count);

	while (now > 1) {
		int seen = atomic_cmpxchg(count, now, now - 1);

		if (seen == now)
			return false;
		now = seen;
	}
	mutex_lock(lock);
	if (atomic_dec_and_test(count))
		return true;
	mutex_unlock(lock);
	return false;
}

/* The expansion ROM decodes its address only while this is on. */
#define PCI_ROM_ADDRESS 0x30
#define NOUVEAU_ROM_ENABLE 1u
static inline int pci_enable_rom(struct pci_dev *pdev)
{
	u32 rom;

	if (pci_read_config_dword(pdev, PCI_ROM_ADDRESS, &rom) || !(rom & ~0x7ffu) || rom == ~0u)
		return -EINVAL;
	return pci_write_config_dword(pdev, PCI_ROM_ADDRESS, rom | NOUVEAU_ROM_ENABLE);
}

static inline void pci_disable_rom(struct pci_dev *pdev)
{
	u32 rom;

	if (!pci_read_config_dword(pdev, PCI_ROM_ADDRESS, &rom))
		pci_write_config_dword(pdev, PCI_ROM_ADDRESS, rom & ~NOUVEAU_ROM_ENABLE);
}

/* Sensor chips beside the graphics chip need drivers of their own, so none is
 * ever found. Cards since Fermi measure in the graphics chip itself. */
#define I2C_MODULE_PREFIX "i2c:"
struct i2c_board_info {
	char type[20];
	unsigned short addr;
	void *platform_data;
};
struct i2c_client {
	struct device dev;
	unsigned short addr;
};
struct i2c_driver {
	int (*detect)(struct i2c_client *, struct i2c_board_info *);
};
#define I2C_BOARD_INFO(name, address) .type = name, .addr = (address)
#define to_i2c_driver(driver) ((void)(driver), (struct i2c_driver *)NULL)
static inline struct i2c_client *i2c_new_client_device(struct i2c_adapter *adapter,
    const struct i2c_board_info *info)
{
	return ERR_PTR(-ENODEV);
}
static inline void i2c_unregister_device(struct i2c_client *client) {}
/* Only compared with, to change the speed for those chips. */
extern const struct i2c_algorithm i2c_bit_algo;

/* Sound over the monitor cable has no counterpart that would be linked. */
#define DL_FLAG_STATELESS 0
#define device_link_add(consumer, supplier, flags) ((void *)(consumer))
#define device_link_remove(consumer, supplier) do { } while (0)
struct component_ops {
	int (*bind)(struct device *, struct device *, void *);
	void (*unbind)(struct device *, struct device *, void *);
};
static inline int component_add(struct device *dev, const struct component_ops *ops)
{
	return -ENODEV;
}
static inline void component_del(struct device *dev, const struct component_ops *ops) {}

/* As many at once as there are processors. */
#define WQ_MAX_ACTIVE mp_ncpus

/* Waits at least one tick, so callers that ask for less look less often. */
static inline int schedule_hrtimeout(const ktime_t *time, int mode)
{
	return schedule_timeout(max_t(long, nsecs_to_jiffies(ktime_to_ns(*time)), 1)) ? -EINTR : 0;
}

/* The firmware of the GSP is a file of this format. */
struct elf64_hdr {
	u8 e_ident[16];
	u16 e_type, e_machine;
	u32 e_version;
	u64 e_entry, e_phoff, e_shoff;
	u32 e_flags;
	u16 e_ehsize, e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx;
};
struct elf64_shdr {
	u32 sh_name, sh_type;
	u64 sh_flags, sh_addr, sh_offset, sh_size;
	u32 sh_link, sh_info;
	u64 sh_addralign, sh_entsize;
};

struct nouveau_drm;
void nouveau_test_copies(struct nouveau_drm *); /* copy.c */
