/* SPDX-License-Identifier: MIT
 * A synthetic driver of the older kind: firmware that cannot scan, a peer
 * that is only added and removed, one callback for all changes. No radio. */
#include "linux/wlan.h"
#include "linux/host.h"

extern int puts(const char *);
extern int printf(const char *, ...);
extern void *calloc(size_t, size_t);
extern void free(void *);
#define CHECK(x) do { if (!(x)) { printf("FAIL line %d: %s\n", __LINE__, #x); return 1; } } while (0)

static int allocations;
static u64 now = 1;
void *host_alloc(size_t n) { allocations++; return calloc(1, n); }
void host_free(void *p) { if (p) allocations--; free(p); }
u64 host_us(void) { return now; }
void host_pause(u64 us) { now += us; }
void host_log(int level, const char *text) { }
u32 host_random(void) { return 1; }
int host_config_read(int o, int n, u32 *v) { return -5; }
int host_config_write(int o, int n, u32 v) { return -5; }
void *host_bar(int i) { return NULL; }
const u8 *host_firmware(const char *name, size_t *n) { return NULL; }
static unsigned done, aborted, frames;
static u16 heard_on;
void host_frame(const u8 *p, u32 n, u16 mhz, s8 dbm, bool d) { frames++; heard_on = mhz; }
void host_scan_done(bool a) { done++; aborted += a; }
void host_sent(u32 cookie, bool ack) { }
void host_link_lost(bool restart) { }

static struct ieee80211_hw *hw;
static struct ieee80211_channel two[14], five[25];
static struct ieee80211_supported_band bands[2] = {
	{ .channels = two, .n_channels = ARRAY_SIZE(two) }, { .channels = five, .n_channels = ARRAY_SIZE(five) },
};
static u16 visited[64];
static u64 arrived[65];
static unsigned visits, begun, ended, prepared, peers_added, peers_removed;
static bool scanning, promiscuous, reject_channel, peer_seen;
static u64 changes;

static int start(struct ieee80211_hw *h) { return h->conf.chandef.chan ? 0 : -EINVAL; }
static void stop(struct ieee80211_hw *h, bool s) { }
static int config(struct ieee80211_hw *h, u32 what)
{
	if (reject_channel && scanning)
		return -EIO;
	if (scanning && visits < ARRAY_SIZE(visited)) {
		arrived[visits] = now;
		visited[visits++] = h->conf.chandef.chan->center_freq;
	}
	return 0;
}
static int add(struct ieee80211_hw *h, struct ieee80211_vif *v) { return 0; }
static void drop(struct ieee80211_hw *h, struct ieee80211_vif *v) { }
static void filter(struct ieee80211_hw *h, unsigned changed, unsigned *total, u64 m)
{
	if (changed & FIF_BCN_PRBRESP_PROMISC)
		promiscuous = *total & FIF_BCN_PRBRESP_PROMISC;
}
static void tx(struct ieee80211_hw *h, struct ieee80211_tx_control *c, struct sk_buff *s)
{
	peer_seen = c->sta;
	ieee80211_free_txskb(h, s);
}
static void bss(struct ieee80211_hw *h, struct ieee80211_vif *v, struct ieee80211_bss_conf *b, u64 what) { changes |= what; }
static int peer(struct ieee80211_hw *h, struct ieee80211_vif *v, struct ieee80211_sta *s) { peers_added++; return 0; }
static int gone(struct ieee80211_hw *h, struct ieee80211_vif *v, struct ieee80211_sta *s) { peers_removed++; return 0; }
static void prepare(struct ieee80211_hw *h, struct ieee80211_vif *v, struct ieee80211_prep_tx_info *i) { prepared++; }
static int scan(struct ieee80211_hw *h, struct ieee80211_vif *v, struct ieee80211_scan_request *r) { return 1; }
static void scan_on(struct ieee80211_hw *h, struct ieee80211_vif *v, const u8 *a) { begun++; scanning = true; }
static void scan_off(struct ieee80211_hw *h, struct ieee80211_vif *v) { ended++; scanning = false; }
static const struct ieee80211_ops ops = {
	.start = start, .stop = stop, .config = config, .add_interface = add, .remove_interface = drop,
	.configure_filter = filter, .tx = tx, .bss_info_changed = bss, .sta_add = peer, .sta_remove = gone,
	.mgd_prepare_tx = prepare, .hw_scan = scan, .sw_scan_start = scan_on, .sw_scan_complete = scan_off,
	.add_chanctx = ieee80211_emulate_add_chanctx, .remove_chanctx = ieee80211_emulate_remove_chanctx,
};
static int probe(struct pci_dev *d, const struct pci_device_id *id)
{
	static const u8 mac[6] = { 2, 0, 0, 0, 0, 1 };
	static const u16 upper[] = { 5180, 5200, 5220, 5240, 5260, 5280, 5300, 5320, 5500, 5520, 5540, 5560, 5580,
		5600, 5620, 5640, 5660, 5680, 5700, 5720, 5745, 5765, 5785, 5805, 5825 };
	hw = ieee80211_alloc_hw(16, &ops);
	if (!hw)
		return -ENOMEM;
	for (int i = 0; i < 14; i++)
		two[i] = (struct ieee80211_channel){ .center_freq = i == 13 ? 2484 : 2412 + 5 * i };
	for (int i = 0; i < 25; i++)
		five[i] = (struct ieee80211_channel){ .center_freq = upper[i] };
	hw->wiphy->bands[0] = &bands[0];
	hw->wiphy->bands[1] = &bands[1];
	memcpy(hw->wiphy->perm_addr, mac, 6);
	return ieee80211_register_hw(hw);
}
static void leave(struct pci_dev *d) { ieee80211_unregister_hw(hw); ieee80211_free_hw(hw); }
static const struct pci_device_id ids[] = { { PCI_DEVICE(1, 1) }, { 0 } };
static struct pci_driver driver = { .name = "old", .id_table = ids, .probe = probe, .remove = leave };
struct pci_driver *lx_driver(int i, const char **name) { return i ? NULL : &driver; }

static void beacon(void)
{
	struct sk_buff *s = lx_skb_alloc(64, 0);
	struct ieee80211_hdr *h = skb_put_zero(s, 40);
	h->frame_control = cpu_to_le16(IEEE80211_FTYPE_MGMT | IEEE80211_STYPE_BEACON);
	struct ieee80211_rx_status *r = IEEE80211_SKB_RXCB(s);
	r->freq = hw->conf.chandef.chan->center_freq;
	r->band = r->freq > 3000;
	ieee80211_rx_napi(hw, NULL, s, NULL);
}
static void run(u64 ms) { for (u64 end = now + ms * 1000; now < end; now += 1000) wlan_poll(); }

int main(void)
{
	static _Alignas(64) u8 pool[65536];
	static const struct wlan_device dev = { .vendor = 1, .device = 1 };
	static const u16 want[] = { 2412, 2417, 2422, 2427, 2432, 2437, 2442, 2447, 2452, 2457, 2462, 2467, 2472,
		5180, 5200, 5220, 5240, 5745, 5765, 5785, 5805, 5825 };
	u8 mac[6];
	dma_addr_t bus;

	wlan_memory(pool, 0x100000, sizeof(pool));
	CHECK(!wlan_open(&dev, NULL, mac));
	int idle = allocations;
	u16 home = hw->conf.chandef.chan->center_freq;
	CHECK(!wlan_scan() && begun == 1 && promiscuous);
	CHECK(wlan_scan() == -EBUSY);
	run(5000);
	CHECK(done == 1 && !aborted && ended == 1 && !promiscuous && allocations == idle);
	CHECK(visits == ARRAY_SIZE(want) && !memcmp(visited, want, sizeof(want)));
	for (unsigned i = 1; i < visits; i++)
		CHECK(arrived[i] - arrived[i - 1] >= 102400 && arrived[i] - arrived[i - 1] <= 130000);
	CHECK(hw->conf.chandef.chan->center_freq == home);
	puts("PASS every permitted channel once, longer than a beacon interval, radar left out, home restored");

	CHECK(!wlan_scan());
	run(1800);
	CHECK(hw->conf.chandef.chan->center_freq == 5200);
	beacon();
	CHECK(frames == 1 && heard_on == 5200);
	wlan_scan_cancel();
	wlan_scan_cancel();
	CHECK(done == 2 && aborted == 1 && ended == 2 && !promiscuous && allocations == idle);
	visits = 0;
	run(1000);
	CHECK(!visits && done == 2);
	puts("PASS cancel ends the scan once and stops the channel changes");

	reject_channel = true;
	CHECK(!wlan_scan());
	run(10);
	CHECK(done == 3 && aborted == 2 && !scanning && allocations == idle);
	reject_channel = false;
	puts("PASS refused channel ends the scan");

	struct wlan_bss b = { .bssid = { 2, 0, 0, 0, 0, 2 }, .mhz = 5180, .beacon_interval = 100, .dtim_period = 1, .ssid = "x", .ssid_length = 1, .basic_rates = 0x10, .rates = 0xff0 };
	static u8 mpdu[64] = { 0xb0 };
	CHECK(wlan_join(&b) == -EPERM && !prepared);
	b.mhz = 5200;
	CHECK(!wlan_join(&b) && prepared == 1 && (changes & BSS_CHANGED_BSSID) && !peers_added);
	CHECK(!wlan_send(mpdu, 30, 0) && !peer_seen);
	changes = 0;
	CHECK(!wlan_associated(1) && peers_added == 1 && (changes & BSS_CHANGED_ASSOC) && !wlan_authorized());
	CHECK(!wlan_send(mpdu, 30, 0) && peer_seen);
	wlan_leave();
	CHECK(peers_removed == 1 && allocations == idle);
	puts("PASS radio prepared before the first frame, peer known from association to leave");

	CHECK(!wlan_scan());
	run(300);
	wlan_close();
	CHECK(!allocations && done == 4 && !scanning);
	puts("PASS close during a scan releases everything");

	lx_dma_reset();
	wlan_memory(pool, 0x100000000ull - 8192, sizeof(pool));
	void *low = lx_dma_alloc(4096, &bus);
	CHECK(low && bus < 0x100000000ull);
	CHECK(!lx_dma_alloc(8192, &bus) && !bus);
	CHECK(lx_dma_mask(DMA_BIT_MASK(32)) && !lx_dma_mask(DMA_BIT_MASK(36)));
	CHECK(lx_dma_alloc(8192, &bus) && bus);
	puts("PASS no DMA address beyond the reach of the adapter");
	return 0;
}
