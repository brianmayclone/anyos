/* SPDX-License-Identifier: MIT
 * Host-only registry for upstream PCI tables. No device is opened. */
#include "pci.h"
#include "host.h"
#include <linux/bcd.h>

extern int puts(const char *);
int check_firmware(void);
int check_reports(void);
#define CHECK(x) do { if (!(x)) { puts("FAIL " #x); return 1; } } while (0)

/* Link targets for the tables. Abort if a lookup ever performs I/O. */
const struct rtw_chip_info rtw8821c_hw_spec = {0}, rtw8822b_hw_spec = {0}, rtw8822c_hw_spec = {0};
const struct dev_pm_ops rtw_pm_ops = {0};
int rtw_pci_probe(struct pci_dev *d, const struct pci_device_id *id) { __builtin_trap(); }
void rtw_pci_remove(struct pci_dev *d) { __builtin_trap(); }
void rtw_pci_shutdown(struct pci_dev *d) { __builtin_trap(); }

struct pci_driver *lx_driver_rtw_8821ce_driver(void);
struct pci_driver *lx_driver_rtw_8822be_driver(void);
struct pci_driver *lx_driver_rtw_8822ce_driver(void);
extern struct pci_driver close_driver, peer_driver;
struct pci_driver *lx_driver(int i, const char **name)
{
	static struct pci_driver *(*const tables[])(void) = {
		lx_driver_rtw_8821ce_driver, lx_driver_rtw_8822be_driver, lx_driver_rtw_8822ce_driver,
	};
	if (i == ARRAY_SIZE(tables) || i == ARRAY_SIZE(tables) + 1) {
		if (name)
			*name = "test station";
		return i == ARRAY_SIZE(tables) ? &close_driver : &peer_driver;
	}
	if ((unsigned)i >= ARRAY_SIZE(tables))
		return NULL;
	struct pci_driver *driver = tables[i]();
	if (name)
		*name = driver->name;
	return driver;
}

static u64 now;
u64 host_us(void) { return now; }
void host_pause(u64 us) { now += us; }
struct request { struct timer_list timer; int calls; };
static void expire(struct timer_list *timer)
{
	struct request *r = from_timer(r, timer, timer);
	r->calls++;
}
static wait_queue_head_t replies;
static int polls;
static irqreturn_t interrupt(int irq, void *arg)
{
	polls++;
	now += 100;
	wake_up(&replies);
	return IRQ_HANDLED;
}

int main(void)
{
	const struct rtw_chip_info *chips[] = {
		&rtw8821c_hw_spec, &rtw8822b_hw_spec, &rtw8822c_hw_spec,
	};
	for (unsigned i = 0; i < ARRAY_SIZE(chips); i++) {
		const struct pci_device_id *entry = lx_driver(i, NULL)->id_table;
		for (; entry->vendor; entry++) {
			CHECK(entry->driver_data == (kernel_ulong_t)chips[i]);
			CHECK(entry->subvendor == PCI_ANY_ID && entry->subdevice == PCI_ANY_ID);
		}
	}
	for (unsigned id = 0; id <= 0xffff; id++) {
		const char *want = NULL;
		switch (id) {
		case 0xb821: case 0xc821: want = "rtw_8821ce"; break;
		case 0xb822: want = "rtw_8822be"; break;
		case 0xc822: case 0xc82f: want = "rtw_8822ce"; break;
		}
		struct wlan_device dev = { .vendor = 0x10ec, .device = id };
		const char *found = wlan_supported(&dev);
		CHECK(want ? found && !__builtin_strcmp(found, want) : !found);
		dev.subsystem_vendor = 0x1234;
		dev.subsystem_device = 0x5678;
		CHECK(wlan_supported(&dev) == found);
		dev.vendor = 0x8086;
		CHECK(!wlan_supported(&dev));
	}
	puts("PASS rtw88 PCI selection across 65536 device numbers");
	struct request r = {0};
	timer_setup(&r.timer, expire, 0);
	CHECK(!mod_timer(&r.timer, 10));
	CHECK(mod_timer(&r.timer, 15));
	now = 10000;
	wlan_poll();
	CHECK(!r.calls);
	now = 15000;
	wlan_poll();
	CHECK(r.calls == 1 && !timer_delete_sync(&r.timer));
	CHECK(!mod_timer(&r.timer, 12));
	CHECK(timer_delete_sync(&r.timer));
	wlan_poll();
	CHECK(r.calls == 1);
	init_waitqueue_head(&replies);
	CHECK(wait_event_timeout(replies, true, 0) == 1);
	CHECK(!wait_event_timeout(replies, false, 0));
	lx_irq_request(interrupt, NULL, NULL);
	CHECK(wait_event_timeout(replies, polls >= 3, 5) > 0 && polls == 3);
	CHECK(!wait_event_timeout(replies, false, 2));
	CHECK(now == 17000 && polls == 20);
	lx_irq_free(NULL);
	now = 17351;
	CHECK(!wait_event_timeout(replies, false, 2));
	CHECK(now == 19000);
	CHECK(__le16_to_cpu(0x8123) == 0x8123);
	for (unsigned i = 0; i < 100; i++) {
		unsigned reg = 0xab00 | ((i / 10) << 4) | (i % 10);
		CHECK(bcd2bin(reg) == i);
	}
	puts("PASS timer, interrupt wait, deadline and BCD");
	return check_firmware() || check_reports();
}
