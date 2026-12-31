/* SPDX-License-Identifier: MIT
 * Feed synthetic reports to the upstream TX queue and advance the host clock. */
#include "main.h"
#include "tx.h"
#include "fw.h"
#include "host.h"

extern int puts(const char *);
#define CHECK(x) do { if (!(x)) { puts("FAIL " #x); return 1; } } while (0)

static unsigned losses, restarts;
void host_link_lost(bool restart)
{
	if (restart)
		restarts++;
	else
		losses++;
}

static unsigned count;
static u32 last;
static bool acked;
void host_sent(u32 cookie, bool ack)
{
	count++;
	last = cookie;
	acked = ack;
}
void host_log(int level, const char *text) {}

static struct rtw_dev dev;
static void enqueue(u8 sn, u32 cookie)
{
	struct sk_buff *packet = lx_skb_alloc(128, 0);
	if (!packet)
		__builtin_trap();
	packet->cookie = cookie;
	rtw_tx_report_enqueue(&dev, packet, sn);
}

static void report(u8 sn, bool success, bool v1)
{
	u8 data[12] = {0};
	struct sk_buff event = { .data = data, .len = sizeof(data) };
	struct rtw_c2h_cmd *cmd = (void *)data;
	cmd->payload[v1 ? 8 : 6] = sn | 3;
	cmd->payload[v1 ? 9 : 0] = success ? 0 : 0x40;
	rtw_tx_report_handle(&dev, &event, v1 ? C2H_CCX_RPT : C2H_CCX_TX_RPT);
}

/* A station that owns a single synthetic channel. No radio operations. */
static struct ieee80211_hw *station;
static int start(struct ieee80211_hw *hw) { return 0; }
static void stop(struct ieee80211_hw *hw, bool suspend) {}
static struct ieee80211_vif *interface;
static int add(struct ieee80211_hw *hw, struct ieee80211_vif *v)
{
	interface = v;
	return 0;
}
static void drop(struct ieee80211_hw *hw, struct ieee80211_vif *v) {}
static void filter(struct ieee80211_hw *hw, unsigned changed, unsigned *total, u64 multicast) {}
extern void fail_allocation(int n);
extern unsigned live_allocations(void);
static unsigned adds, assignments, releases, removals, changes;
static bool reject_add, reject_assign;
static int configure(struct ieee80211_hw *hw, u32 flags)
{
	if (flags != IEEE80211_CONF_CHANGE_CHANNEL || hw->conf.chandef.center_freq1 != 2412)
		__builtin_trap();
	adds++;
	return reject_add ? -EBUSY : 0;
}
static void release(struct ieee80211_hw *hw, struct ieee80211_chanctx_conf *c)
{
	removals++;
}
static int assign(struct ieee80211_hw *hw, struct ieee80211_vif *v,
		  struct ieee80211_bss_conf *b, struct ieee80211_chanctx_conf *c)
{
	assignments++;
	return reject_assign ? -EBUSY : 0;
}
static void unassign(struct ieee80211_hw *hw, struct ieee80211_vif *v,
		     struct ieee80211_bss_conf *b, struct ieee80211_chanctx_conf *c)
{
	if (b->chanctx_conf != c)
		__builtin_trap();
	releases++;
}
static void changed(struct ieee80211_hw *hw, struct ieee80211_vif *v, struct ieee80211_bss_conf *b, u64 flags)
{
	changes++;
}
static int reject_queue = -1;
static bool reject_station;
static enum ieee80211_sta_state reject_step, accepted;
static unsigned connected, disconnected;
static void association(struct ieee80211_hw *hw, struct ieee80211_vif *v, u64 flags)
{
	if (flags != BSS_CHANGED_ASSOC || v->cfg.assoc != !!v->cfg.aid)
		__builtin_trap();
	if (v->cfg.assoc)
		connected++;
	else
		disconnected++;
}
static unsigned configured_queues, transitions;
static int configure_queue(struct ieee80211_hw *hw, struct ieee80211_vif *v,
			   unsigned link, u16 ac, const struct ieee80211_tx_queue_params *params)
{
	if (ac != configured_queues++ || !v->bss_conf.chanctx_conf)
		__builtin_trap();
	return ac == reject_queue ? -EBUSY : 0;
}
static int advance(struct ieee80211_hw *hw, struct ieee80211_vif *v, struct ieee80211_sta *s,
		   enum ieee80211_sta_state old, enum ieee80211_sta_state next)
{
	transitions++;
	if (old != accepted || (old + 1 != next && next + 1 != old))
		__builtin_trap();
	if (reject_station || (next > old && next == reject_step))
		return -EBUSY;
	accepted = next;
	return 0;
}
static void transmit(struct ieee80211_hw *hw, struct ieee80211_tx_control *ctrl, struct sk_buff *s)
{
	struct sk_buff *copy = skb_copy(s, GFP_KERNEL);
	if (!copy || copy->cookie || !ctrl->sta || IEEE80211_SKB_CB(s)->control.use_rts)
		__builtin_trap();
	kfree_skb(copy);
	rtw_tx_report_enqueue(&dev, s, 16);
}
static struct ieee80211_scan_request *pending_request;
static unsigned scan_done, scan_live_at_completion;
static bool scan_cancelled, checked_remove;
void host_scan_done(bool aborted)
{
	scan_live_at_completion = live_allocations();
	scan_done++;
}
static int begin_scan(struct ieee80211_hw *hw, struct ieee80211_vif *v,
		      struct ieee80211_scan_request *request)
{
	pending_request = request;
	return 0;
}
static void cancel_scan(struct ieee80211_hw *hw, struct ieee80211_vif *v)
{
	/* The driver never reports completion for this cancellation. */
	scan_cancelled = pending_request != NULL;
}
static int probe(struct pci_dev *d, const struct pci_device_id *id)
{
	static const struct ieee80211_ops ops = {
		.start = start, .stop = stop, .tx = transmit, .configure_filter = filter,
		.add_interface = add, .remove_interface = drop, .sta_state = advance, .conf_tx = configure_queue,
		.vif_cfg_changed = association,
		.hw_scan = begin_scan, .cancel_hw_scan = cancel_scan,
		.assign_vif_chanctx = assign, .unassign_vif_chanctx = unassign,
		.config = configure, .add_chanctx = ieee80211_emulate_add_chanctx, .remove_chanctx = release, .link_info_changed = changed,
	};
	static struct ieee80211_channel ch[] = { { .center_freq = 2412 }, { .center_freq = 2437 } };
	static struct ieee80211_supported_band band = { .channels = ch, .n_channels = 2 };
	station = ieee80211_alloc_hw(0, &ops);
	if (!station)
		return -ENOMEM;
	station->wiphy->bands[NL80211_BAND_2GHZ] = &band;
	return ieee80211_register_hw(station);
}
static void remove_device(struct pci_dev *d)
{
	if (pending_request) {
		struct cfg80211_scan_request *req = &pending_request->req;
		checked_remove = req->n_channels == 2 && req->channels[0]->center_freq == 2412 &&
				 req->channels[1]->center_freq == 2437;
		pending_request = NULL;
	}
	ieee80211_unregister_hw(station);
	ieee80211_free_hw(station);
	station = NULL;
}
static const struct pci_device_id ids[] = { { PCI_DEVICE(0x1234, 0x5679) }, {} };
struct pci_driver peer_driver = { .id_table = ids, .probe = probe, .remove = remove_device };

static int check_association(const struct wlan_bss *b, const u8 *mac)
{
	const enum ieee80211_sta_state steps[] = {
		IEEE80211_STA_AUTH, IEEE80211_STA_ASSOC, IEEE80211_STA_AUTHORIZED,
		IEEE80211_STA_NOTEXIST, /* accept every upward transition */
	};
	unsigned baseline = live_allocations();
	for (unsigned i = 0; i < ARRAY_SIZE(steps); i++) {
		reject_step = steps[i];
		configured_queues = connected = disconnected = 0;
		CHECK(!wlan_join(b));
		struct ieee80211_sta *peer = ieee80211_find_sta_by_ifaddr(station, b->bssid, mac);
		CHECK(peer && !peer->aid && !interface->cfg.aid && !interface->cfg.assoc);
		u16 aid = 31 + i;
		if (reject_step == IEEE80211_STA_AUTH || reject_step == IEEE80211_STA_ASSOC) {
			CHECK(wlan_associated(aid) == -EBUSY);
			CHECK(!peer->aid && !interface->cfg.aid && !interface->cfg.assoc);
			CHECK(!connected && !disconnected && wlan_authorized() == -EINVAL);
		} else {
			CHECK(!wlan_associated(aid));
			CHECK(peer->aid == aid && interface->cfg.aid == aid && interface->cfg.assoc);
			CHECK(connected == 1 && !disconnected);
			CHECK(wlan_authorized() == (reject_step == IEEE80211_STA_AUTHORIZED ? -EBUSY : 0));
			CHECK(peer->aid == aid && interface->cfg.aid == aid && interface->cfg.assoc);
			CHECK(connected == 1 && !disconnected);
		}
		wlan_leave();
		CHECK(accepted == IEEE80211_STA_NOTEXIST && !interface->cfg.aid && !interface->cfg.assoc);
		CHECK(disconnected == connected && live_allocations() == baseline);
	}
	puts("PASS association ID cleanup after AUTH, ASSOC, authorization and normal leave");
	/* The mock keeps its last accepted state on a refused downgrade. */
	configured_queues = connected = disconnected = 0;
	CHECK(!wlan_join(b));
	CHECK(!wlan_associated(47));
	CHECK(!wlan_authorized());
	unsigned before = transitions;
	reject_station = true;
	wlan_leave();
	reject_station = false;
	CHECK(accepted == IEEE80211_STA_AUTHORIZED && transitions == before + 1);
	CHECK(!interface->cfg.assoc && !interface->cfg.aid);
	CHECK(!ieee80211_find_sta_by_ifaddr(station, b->bssid, mac));
	wlan_leave();
	CHECK(connected == 1 && disconnected == 1 && live_allocations() == baseline);
	puts("PASS association withdrawn once after rejected downgrade");
	return 0;
}

static int check_peer(void)
{
	struct wlan_device card = { .vendor = 0x1234, .device = 0x5679 };
	struct wlan_bss b = { .mhz = 2412, .bssid = {2, 0, 0, 0, 0, 2} };
	u8 local[6] = {2, 0, 0, 0, 0, 1}, mac[6], frame[24] = {8};
	CHECK(!wlan_open(&card, local, mac));
	CHECK(!ieee80211_find_sta_by_ifaddr(station, b.bssid, mac));
	unsigned baseline = live_allocations();
	/* Context, station and every station queue, including the management queue. */
	for (unsigned n = 1; n <= 2 + ARRAY_SIZE(((struct ieee80211_sta *)0)->txq); n++) {
		fail_allocation(n);
		CHECK(wlan_join(&b) == -ENOMEM);
		CHECK(!adds && !assignments && !releases && !removals && !changes);
		CHECK(live_allocations() == baseline);
		CHECK(!ieee80211_find_sta_by_ifaddr(station, b.bssid, mac));
		CHECK(!interface->bss_conf.chanctx_conf && !interface->bss_conf.chanreq.oper.chan);
	}
	puts("PASS all 19 join allocations fail before channel callbacks");
	struct ieee80211_channel *old = &station->wiphy->bands[NL80211_BAND_2GHZ]->channels[1];
	cfg80211_chandef_create(&station->conf.chandef, old, NL80211_CHAN_NO_HT);
	interface->bss_conf.chanreq.oper = station->conf.chandef;
	reject_add = true;
	CHECK(wlan_join(&b) == -EBUSY);
	CHECK(adds == 1 && !assignments && !releases && !removals && !changes);
	CHECK(live_allocations() == baseline);
	CHECK(station->conf.chandef.chan == old && interface->bss_conf.chanreq.oper.chan == old);
	CHECK(station->conf.chandef.center_freq1 == 2437 && interface->bss_conf.chanreq.oper.center_freq1 == 2437);
	CHECK(!interface->bss_conf.chanctx_conf);
	reject_add = false;
	reject_assign = true;
	CHECK(wlan_join(&b) == -EBUSY);
	wlan_leave();
	CHECK(adds == 2 && assignments == 1 && !releases && removals == 1 && !changes);
	CHECK(live_allocations() == baseline);
	CHECK(station->conf.chandef.chan == old && interface->bss_conf.chanreq.oper.chan == old);
	CHECK(station->conf.chandef.center_freq1 == 2437 && interface->bss_conf.chanreq.oper.center_freq1 == 2437);
	CHECK(!interface->bss_conf.chanctx_conf);
	reject_assign = false;
	struct wlan_bss rejected = b;
	rejected.ssid_length = 3;
	rejected.ssid[0] = 7;
	rejected.ssid[2] = 9;
	rejected.beacon_interval = 100;
	rejected.dtim_period = 2;
	rejected.basic_rates = 3;
	interface->cfg.ssid_len = 1;
	interface->cfg.ssid[0] = 42;
	interface->bss_conf.beacon_int = 77;
	for (unsigned i = 0; i <= IEEE80211_NUM_ACS; i++) {
		reject_queue = i;
		reject_station = i == IEEE80211_NUM_ACS;
		configured_queues = 0;
		CHECK(wlan_join(&rejected) == -EBUSY);
		CHECK(configured_queues == (reject_station ? i : i + 1));
		CHECK(transitions == (unsigned)reject_station);
		wlan_leave();
		CHECK(!changes && releases == i + 1 && removals == i + 2);
		CHECK(adds == i + 3 && assignments == i + 2);
		CHECK(!interface->bss_conf.chanctx_conf && interface->bss_conf.chanreq.oper.chan == old);
		CHECK(station->conf.chandef.chan == old && interface->bss_conf.beacon_int == 77);
		CHECK(!interface->bss_conf.dtim_period && !interface->bss_conf.basic_rates);
		CHECK(!interface->bss_conf.use_short_slot && !interface->cfg.ap_addr[0]);
		CHECK(interface->cfg.ssid_len == 1 && interface->cfg.ssid[0] == 42 && !interface->cfg.ssid[2]);
		CHECK(!ieee80211_find_sta_by_ifaddr(station, b.bssid, mac));
		CHECK(live_allocations() == baseline);
	}
	puts("PASS queue and station rejection restore channel and BSS without link notification");
	reject_station = false;
	reject_queue = -1;
	configured_queues = 0;
	CHECK(!wlan_join(&b));
	CHECK(configured_queues == IEEE80211_NUM_ACS && transitions == 2);
	CHECK(station->conf.chandef.chan == station->wiphy->bands[NL80211_BAND_2GHZ]->channels);
	CHECK(interface->bss_conf.chanreq.oper.chan == station->conf.chandef.chan);
	CHECK(station->conf.chandef.center_freq1 == 2412 && interface->bss_conf.chanreq.oper.center_freq1 == 2412);
	puts("PASS rejected channel restores 2437 before retry on 2412");
	struct ieee80211_sta *peer = ieee80211_find_sta_by_ifaddr(station, b.bssid, mac);
	CHECK(peer && !memcmp(peer->addr, b.bssid, 6));
	CHECK(ieee80211_find_sta_by_ifaddr(station, b.bssid, NULL) == peer);
	CHECK(!ieee80211_find_sta_by_ifaddr(station, mac, mac));
	CHECK(!ieee80211_find_sta_by_ifaddr(station, b.bssid, b.bssid));
	CHECK(!ieee80211_find_sta_by_ifaddr(NULL, b.bssid, mac));
	unsigned before = count;
	CHECK(!wlan_send(frame, sizeof(frame), 104) && count == before);
	report(16, true, true);
	CHECK(count == before + 1 && last == 104 && acked);
	timer_delete_sync(&dev.tx_report.purge_timer);
	wlan_leave();
	CHECK(!ieee80211_find_sta_by_ifaddr(station, b.bssid, mac));
	CHECK(adds == 8 && assignments == 7 && releases == 6 && removals == 7 && changes == 2 && transitions == 3);
	CHECK(live_allocations() == baseline);
	puts("PASS channel ownership on allocation, add and assign failure, retry and leave");
	/* Exercise config rollback without the outer wlan_join cleanup. */
	struct ieee80211_chanctx_conf attempt = {0};
	cfg80211_chandef_create(&attempt.def, station->wiphy->bands[NL80211_BAND_2GHZ]->channels, NL80211_CHAN_NO_HT);
	cfg80211_chandef_create(&station->conf.chandef, old, NL80211_CHAN_NO_HT);
	reject_add = true;
	CHECK(ieee80211_emulate_add_chanctx(station, &attempt) == -EBUSY);
	CHECK(adds == 9 && station->conf.chandef.chan == old && station->conf.chandef.center_freq1 == 2437);
	reject_add = false;
	puts("PASS isolated config rejection restores previous channel");
	CHECK(!check_association(&b, mac));
	wlan_close();
	puts("PASS station and interface selection, packet copy and TX status");

	unsigned before_scan_open = live_allocations();
	CHECK(!wlan_open(&card, local, mac));
	CHECK(!wlan_scan());
	wlan_scan_cancel();
	wlan_close();
	CHECK(live_allocations() == before_scan_open);
	CHECK(scan_cancelled && checked_remove && !scan_done);

	CHECK(!wlan_open(&card, local, mac));
	unsigned idle = live_allocations();
	for (int n = 1; n <= 2; n++) {
		fail_allocation(n);
		CHECK(wlan_scan() == -ENOMEM);
		CHECK(!pending_request && !scan_done && live_allocations() == idle);
	}
	CHECK(!wlan_scan());
	struct ieee80211_hw foreign = {0};
	struct cfg80211_scan_info info = {0};
	ieee80211_scan_completed(&foreign, &info);
	CHECK(!scan_done && wlan_scan() == -EBUSY);
	pending_request = NULL;
	ieee80211_scan_completed(station, &info);
	CHECK(scan_done == 1 && scan_live_at_completion == idle && live_allocations() == idle);
	ieee80211_scan_completed(station, &info);
	CHECK(scan_done == 1 && scan_live_at_completion == idle && live_allocations() == idle);
	wlan_close();
	CHECK(live_allocations() == before_scan_open);
	puts("PASS scan cancel through removal, reopen, foreign and duplicate completion");
	return 0;
}

int check_reports(void)
{
	ieee80211_connection_loss(NULL);
	ieee80211_beacon_loss(NULL);
	CHECK(losses == 2 && !restarts);
	ieee80211_restart_hw(NULL);
	CHECK(losses == 2 && restarts == 1);
	puts("PASS hardware restart distinct from beacon and connection loss");
	static _Alignas(64) u8 pool[4096];
	wlan_memory(pool, 0x100000, sizeof(pool));
	skb_queue_head_init(&dev.tx_report.queue);
	timer_setup(&dev.tx_report.purge_timer, rtw_tx_report_purge_timer, 0);
	enqueue(4, 101);
	enqueue(8, 102);
	report(12, true, false);
	CHECK(!count);
	report(8, false, true);
	CHECK(count == 1 && last == 102 && !acked);
	report(8, true, false);
	CHECK(count == 1);
	report(4, true, false);
	CHECK(count == 2 && last == 101 && acked);
	enqueue(12, 103);
	host_pause(499000);
	wlan_poll();
	CHECK(count == 2);
	host_pause(1000);
	wlan_poll();
	CHECK(skb_queue_empty(&dev.tx_report.queue));
	CHECK(count == 3 && last == 103 && !acked);
	report(12, true, true);
	CHECK(count == 3);
	struct sk_buff *untracked = lx_skb_alloc(32, 0);
	CHECK(untracked);
	ieee80211_free_txskb(NULL, untracked);
	CHECK(count == 3);
	struct sk_buff *dropped = lx_skb_alloc(32, 0);
	CHECK(dropped);
	dropped->cookie = 105;
	ieee80211_free_txskb(NULL, dropped);
	CHECK(count == 4 && last == 105 && !acked);
	puts("PASS reordered, duplicate, missing and late TX reports");

	u8 ies[27] = { WLAN_EID_HT_OPERATION, 22, 6, [24] = WLAN_EID_DS_PARAMS, 1, 11 };
	CHECK(cfg80211_get_ies_channel_number(ies, sizeof(ies), NL80211_BAND_2GHZ) == 11);
	CHECK(cfg80211_get_ies_channel_number(ies, 26, NL80211_BAND_2GHZ) == 6);
	CHECK(cfg80211_get_ies_channel_number(ies, 23, NL80211_BAND_2GHZ) == -1);
	CHECK(cfg80211_get_ies_channel_number(ies, sizeof(ies), NL80211_BAND_6GHZ) == -1);
	puts("PASS DS preference, HT fallback and truncated channel elements");
	return check_peer();
}
