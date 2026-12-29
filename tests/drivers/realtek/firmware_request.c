/* SPDX-License-Identifier: MIT
 * Synthetic firmware on the host. Exercise probe waits and normal polling. */
#include "wlan.h"
#include "host.h"

extern void *calloc(size_t, size_t);
extern void free(void *);
extern int puts(const char *);
extern bool lx_probing;
#define CHECK(x) do { if (!(x)) { puts("FAIL " #x); return 1; } } while (0)

static unsigned live, reads;
static int fail_at;
void fail_allocation(int n) { fail_at = n; }
unsigned live_allocations(void) { return live; }
void *host_alloc(size_t bytes)
{
	if (fail_at > 0 && !--fail_at)
		return NULL;
	void *p = calloc(1, bytes);
	if (p)
		live++;
	return p;
}
void host_free(void *p)
{
	if (p)
		live--;
	free(p);
}
const u8 *host_firmware(const char *name, size_t *size)
{
	reads++;
	if (__builtin_strcmp(name, "test.bin"))
		return NULL;
	u8 *data = host_alloc(3);
	if (data) {
		*size = 3;
		memcpy(data, "abc", 3);
	}
	return data;
}

struct result {
	struct completion ready;
	unsigned calls;
	const struct firmware *file;
};
static void loaded(const struct firmware *file, void *arg)
{
	struct result *r = arg;
	r->calls++;
	r->file = file;
	complete(&r->ready);
}

/* A synthetic driver whose start times out with two outstanding reads.
 * Removal owns the context until the last callback has returned. */
struct pending {
	struct result first, second;
	int retry;
};
static unsigned removals, unrelated;
static void unrelated_work(struct work_struct *work) { unrelated++; }
static void retry_on_failure(const struct firmware *file, void *arg)
{
	struct pending *p = arg;
	loaded(file, &p->first);
	if (!file)
		p->retry = lx_request_firmware("test.bin", &p->first, loaded);
}
static int start(struct ieee80211_hw *hw)
{
	struct pending *p = hw->priv;
	if (lx_request_firmware("test.bin", p, retry_on_failure) ||
	    lx_request_firmware("missing.bin", &p->second, loaded))
		__builtin_trap();
	return wait_for_completion_timeout(&p->first.ready, 1) ? -EINVAL : -EIO;
}
static int probe(struct pci_dev *dev, const struct pci_device_id *id)
{
	static const struct ieee80211_ops ops = { .start = start };
	struct ieee80211_hw *hw = ieee80211_alloc_hw(sizeof(struct pending), &ops);
	if (!hw)
		return -ENOMEM;
	pci_set_drvdata(dev, hw);
	return ieee80211_register_hw(hw);
}
static void remove_device(struct pci_dev *dev)
{
	struct ieee80211_hw *hw = pci_get_drvdata(dev);
	struct pending *p = hw->priv;
	if (p->first.calls == 1 && p->second.calls == 1 && !p->first.file &&
	    !p->second.file && p->retry == -EBUSY &&
	    lx_request_firmware("test.bin", p, retry_on_failure) == -EBUSY)
		removals++;
	ieee80211_unregister_hw(hw);
	ieee80211_free_hw(hw);
}
static const struct pci_device_id ids[] = { { PCI_DEVICE(0x1234, 0x5678) }, {} };
struct pci_driver close_driver = { .id_table = ids, .probe = probe, .remove = remove_device };

static int check_close(void)
{
	struct wlan_device dev = { .vendor = 0x1234, .device = 0x5678 };
	const u8 own[6] = {2, 0, 0, 0, 0, 1};
	u8 mac[6];
	unsigned before = reads;
	for (unsigned i = 1; i <= 2; i++) {
		struct work_struct work;
		INIT_WORK(&work, unrelated_work);
		schedule_work(&work);
		CHECK(wlan_open(&dev, own, mac) == -EIO);
		CHECK(removals == i && reads == before && !live);
		CHECK(unrelated == i - 1);
		wlan_poll();
		CHECK(unrelated == i && reads == before && !live);
	}
	/* A timeout without teardown still permits normal completion. */
	struct result late = {0};
	CHECK(!lx_request_firmware("test.bin", &late, loaded));
	CHECK(!wait_for_completion_timeout(&late.ready, 1));
	CHECK(!late.calls && reads == before);
	wlan_poll();
	CHECK(late.calls == 1 && late.file && reads == before + 1);
	release_firmware(late.file);
	CHECK(!live);
	puts("PASS timeout without close still delivers firmware");
	puts("PASS two start timeouts, firmware callbacks before removal, unrelated work preserved");
	return 0;
}

int check_firmware(void)
{
	struct result ok = {0}, missing = {0};
	CHECK(lx_request_firmware(NULL, &ok, loaded) == -EINVAL);
	CHECK(lx_request_firmware("", &ok, loaded) == -EINVAL);
	CHECK(lx_request_firmware("test.bin", &ok, NULL) == -EINVAL);
	char name[] = "test.bin";
	CHECK(!request_firmware_nowait(THIS_MODULE, true, name, NULL, GFP_KERNEL, &ok, loaded));
	name[0] = 'X';
	CHECK(!request_firmware_nowait(THIS_MODULE, true, name, NULL, GFP_KERNEL, &missing, loaded));
	CHECK(!reads && !ok.calls && !missing.calls);
	lx_probing = true;
	CHECK(wait_for_completion_timeout(&ok.ready, 10));
	CHECK(wait_for_completion_timeout(&missing.ready, 10));
	lx_probing = false;
	CHECK(reads == 2 && ok.calls == 1 && missing.calls == 1);
	CHECK(!missing.file && ok.file && ok.file->size == 3 && !memcmp(ok.file->data, "abc", 3));
	release_firmware(ok.file);
	CHECK(!live);

	/* Request, file descriptor, then file data. Only the first failure
	 * happens before the worker takes ownership of the request. */
	for (int n = 1; n <= 3; n++) {
		struct result r = {0};
		fail_at = n;
		int rc = request_firmware_nowait(THIS_MODULE, true, "test.bin", NULL, GFP_KERNEL, &r, loaded);
		CHECK(rc == (n == 1 ? -ENOMEM : 0) && !r.calls);
		wlan_poll();
		wlan_poll();
		CHECK(r.calls == (n != 1) && !r.file && !live);
	}
	CHECK(!lx_request_firmware("test.bin", &ok, loaded));
	wlan_poll();
	CHECK(ok.calls == 2 && ok.file);
	release_firmware(ok.file);
	CHECK(!live);
	puts("PASS deferred firmware reads, callback ownership and allocation failures");

	struct cfg80211_ssid a = { .ssid = {1, 0, 3}, .ssid_len = 3 }, b = a;
	CHECK(cfg80211_ssid_eq(&a, &b));
	b.ssid[2]++;
	CHECK(!cfg80211_ssid_eq(&a, &b));
	b.ssid_len = 2;
	CHECK(!cfg80211_ssid_eq(&a, &b));
	a.ssid_len = 2;
	CHECK(cfg80211_ssid_eq(&a, &b));
	CHECK(!cfg80211_ssid_eq(&a, NULL) && !cfg80211_ssid_eq(NULL, &b));
	a.ssid_len = b.ssid_len = 33;
	CHECK(!cfg80211_ssid_eq(&a, &b));
	puts("PASS binary SSID comparison");
	return check_close();
}
