/* SPDX-License-Identifier: MIT
 * One managed station on top of a driver. Authentication, association and
 * key exchange run in the system's station worker, which hands complete
 * MPDUs to this layer. */
#include "wlan.h"
#include "host.h"

struct pci_driver *lx_driver(int index, const char **name);
extern bool lx_probing;

static struct ieee80211_hw *hw;
static const struct ieee80211_ops *ops;
static struct pci_dev pci;
static struct pci_driver *driver;
static struct ieee80211_vif *vif;
static struct ieee80211_sta *sta;
static struct ieee80211_chanctx_conf *context;
static enum ieee80211_sta_state state;
static bool added; /* accepted by a driver that only knows add and remove */
static struct ieee80211_scan_request *scan;
static struct ieee80211_channel *scan_channels;
static bool registered, started, hinted;
static struct ieee80211_channel *channel(u16 mhz);
static unsigned long heard[NUM_NL80211_BANDS][4]; /* channel index with a beacon */

/* ---- driver registration ---- */
struct ieee80211_hw *ieee80211_alloc_hw(size_t priv, const struct ieee80211_ops *o)
{
	struct ieee80211_hw *h = lx_alloc(ALIGN(sizeof(*h), 16) + priv);
	if (!h)
		return NULL;
	h->wiphy = lx_alloc(sizeof(*h->wiphy));
	if (!h->wiphy) {
		lx_free(h);
		return NULL;
	}
	h->priv = (u8 *)h + ALIGN(sizeof(*h), 16);
	h->wiphy->rts_threshold = U32_MAX;
	hw = h; ops = o;
	return h;
}
void ieee80211_free_hw(struct ieee80211_hw *h) { lx_free(h->wiphy); lx_free(h); if (hw == h) hw = NULL; }
struct ieee80211_hw *lx_wiphy_hw(struct wiphy *w) { return hw; }
#define FLAG_NAMES 24
static const char *flag_names[FLAG_NAMES];
static bool flag(const char *name, bool set)
{
	for (int i = 0; i < FLAG_NAMES; i++) {
		if (!flag_names[i]) {
			if (set)
				flag_names[i] = name;
			return set;
		}
		const char *a = flag_names[i], *b = name;
		while (*a && *a == *b) { a++; b++; }
		if (*a == *b)
			return true;
	}
	return false;
}
void lx_hw_flag_set(struct ieee80211_hw *h, const char *n) { flag(n, true); }
bool lx_hw_flag_check(struct ieee80211_hw *h, const char *n) { return flag(n, false); }

/* Conservative world profile. The system never initiates radiation on a
 * 5 GHz channel before it heard an access point there, and leaves channels
 * with radar detection and all of 6 GHz out. */
static void apply_world_profile(void)
{
	for (int b = 0; b < NUM_NL80211_BANDS; b++) {
		struct ieee80211_supported_band *s = hw->wiphy->bands[b];
		for (int i = 0; s && i < s->n_channels; i++) {
			struct ieee80211_channel *c = &s->channels[i];
			c->band = b;
			c->max_power = c->max_reg_power = 20;
			c->flags &= ~(IEEE80211_CHAN_NO_IR | IEEE80211_CHAN_RADAR | IEEE80211_CHAN_DISABLED);
			if (b == NL80211_BAND_2GHZ && c->center_freq > 2462)
				c->flags |= c->center_freq > 2472 ? IEEE80211_CHAN_DISABLED : IEEE80211_CHAN_NO_IR;
			if (b == NL80211_BAND_5GHZ) {
				c->flags |= IEEE80211_CHAN_NO_IR;
				if (c->center_freq >= 5250 && c->center_freq <= 5730)
					c->flags |= IEEE80211_CHAN_RADAR;
				if (c->center_freq > 5825)
					c->flags |= IEEE80211_CHAN_DISABLED;
			}
			if (b == NL80211_BAND_6GHZ)
				c->flags |= IEEE80211_CHAN_DISABLED;
		}
	}
}
int ieee80211_register_hw(struct ieee80211_hw *h) { apply_world_profile(); registered = true; return 0; }
void ieee80211_unregister_hw(struct ieee80211_hw *h) { registered = false; }
void lx_regulatory_hint(struct wiphy *w, const char *alpha2)
{
	struct regulatory_request r = { .initiator = NL80211_REGDOM_SET_BY_DRIVER, .alpha2 = { alpha2[0], alpha2[1] } };
	if (w->reg_notifier) {
		hinted = true;
		w->reg_notifier(w, &r);
	}
}
void lx_rfkill(struct wiphy *w, bool blocked) { if (blocked) lx_log(1, "wlan: radio switch is off\n"); }

/* ---- channel contexts, native or through the plain channel setting ---- */
int ieee80211_emulate_add_chanctx(struct ieee80211_hw *h, struct ieee80211_chanctx_conf *c)
{
	struct cfg80211_chan_def previous = h->conf.chandef;
	h->conf.chandef = c->def;
	int r = ops->config(h, IEEE80211_CONF_CHANGE_CHANNEL);
	if (r)
		h->conf.chandef = previous;
	return r;
}
void ieee80211_emulate_remove_chanctx(struct ieee80211_hw *h, struct ieee80211_chanctx_conf *c) { }
void ieee80211_emulate_change_chanctx(struct ieee80211_hw *h, struct ieee80211_chanctx_conf *c, u32 changed) { ieee80211_emulate_add_chanctx(h, c); }
int ieee80211_emulate_switch_vif_chanctx(struct ieee80211_hw *h, struct ieee80211_vif_chanctx_switch *s, int n, enum ieee80211_chanctx_switch_mode m) { return -EOPNOTSUPP; }

/* ---- start and stop ---- */
static struct ieee80211_txq *new_txq(struct ieee80211_sta *peer, u8 tid)
{
	struct ieee80211_txq *q = lx_alloc(sizeof(*q) + hw->txq_data_size);
	if (!q)
		return NULL;
	q->vif = vif; q->sta = peer; q->tid = tid; q->ac = IEEE80211_AC_BE;
	skb_queue_head_init(&q->queue);
	return q;
}
static void free_txq(struct ieee80211_txq *q) { if (q) { skb_queue_purge(&q->queue); lx_free(q); } }

static const struct pci_device_id *match(const struct wlan_device *d, struct pci_driver **out, const char **name)
{
	struct pci_driver *one;
	for (int i = 0; (one = lx_driver(i, name)); i++)
		for (const struct pci_device_id *t = one->id_table; t->vendor; t++)
			if (t->vendor == d->vendor && t->device == d->device && (t->subvendor == PCI_ANY_ID || t->subvendor == d->subsystem_vendor) && (t->subdevice == PCI_ANY_ID || t->subdevice == d->subsystem_device)) {
				*out = one;
				return t;
			}
	return NULL;
}
const char *wlan_supported(const struct wlan_device *d)
{
	struct pci_driver *one; const char *name;
	return match(d, &one, &name) ? name : NULL;
}

int wlan_open(const struct wlan_device *d, const u8 own[6], u8 mac[6])
{
	const struct pci_device_id *id = NULL;
	int r;

	id = match(d, &driver, NULL);
	if (!id || hw)
		return -ENODEV;
	pci = (struct pci_dev){ .vendor = d->vendor, .device = d->device, .subsystem_vendor = d->subsystem_vendor, .subsystem_device = d->subsystem_device, .revision = d->revision };
	pci.dev.pdev = &pci;
	lx_dma_reset();
	lx_probing = true;
	r = driver->probe(&pci, id);
	lx_probing = false;
	if (r || !registered) {
		driver = NULL;
		return r ? r : -EIO;
	}
	/* Drivers pick their power tables when a country is announced. Without
	 * a country of its own the adapter gets the world profile. */
	if (!hinted && hw->wiphy->reg_notifier) {
		struct regulatory_request world = { .initiator = NL80211_REGDOM_SET_BY_CORE, .alpha2 = "00" };
		hw->wiphy->reg_notifier(hw->wiphy, &world);
	}
	if (own && is_valid_ether_addr(own))
		memcpy(hw->wiphy->perm_addr, own, 6);
	memcpy(mac, hw->wiphy->perm_addr, 6);
	if (!is_valid_ether_addr(mac)) {
		r = -EINVAL;
		goto fail;
	}
	/* Received frames are labelled with this channel, even before a scan. */
	for (int b = 0; b < NUM_NL80211_BANDS && !hw->conf.chandef.chan; b++)
		if (hw->wiphy->bands[b] && hw->wiphy->bands[b]->n_channels)
			cfg80211_chandef_create(&hw->conf.chandef, &hw->wiphy->bands[b]->channels[0], NL80211_CHAN_NO_HT);
	r = ops->start(hw);
	if (r)
		goto fail;
	started = true;
	vif = lx_alloc(sizeof(*vif) + hw->vif_data_size);
	if (!vif) {
		r = -ENOMEM;
		goto fail;
	}
	vif->type = NL80211_IFTYPE_STATION;
	memcpy(vif->addr, mac, 6);
	vif->bss_conf.vif = vif;
	vif->bss_conf.bssid = vif->cfg.ap_addr;
	vif->bss_conf.txpower = 20;
	memcpy(vif->bss_conf.addr, mac, 6);
	vif->link_conf[0] = &vif->bss_conf;
	vif->cab_queue = IEEE80211_INVAL_HW_QUEUE;
	for (int i = 0; i < 4; i++)
		vif->hw_queue[i] = i;
	vif->txq = new_txq(NULL, 0);
	r = vif->txq ? ops->add_interface(hw, vif) : -ENOMEM;
	if (r) {
		free_txq(vif->txq); lx_free(vif); vif = NULL;
		goto fail;
	}
	unsigned filter = 0;
	ops->configure_filter(hw, 0, &filter, 0);
	return 0;
fail:
	wlan_close();
	return r;
}
/* ---- a scan for firmware that cannot change channels on its own ---- */
#define DWELL_MS 120 /* longer than the usual beacon interval of 102.4 ms */
static struct delayed_work hop;
static struct cfg80211_chan_def home;
static u32 hop_at;
static bool hopping;
static void hear_all(bool on)
{
	unsigned filter = on ? FIF_BCN_PRBRESP_PROMISC : 0;
	ops->configure_filter(hw, FIF_BCN_PRBRESP_PROMISC, &filter, 0);
}
static void hop_end(bool aborted)
{
	struct cfg80211_scan_info info = { .aborted = aborted };
	if (!hopping)
		return;
	hopping = false;
	cancel_delayed_work_sync(&hop);
	ops->sw_scan_complete(hw, vif);
	hear_all(false);
	hw->conf.chandef = home;
	ops->config(hw, IEEE80211_CONF_CHANGE_CHANNEL);
	ieee80211_scan_completed(hw, &info);
}
static void hop_next(struct work_struct *work)
{
	if (!hopping)
		return;
	if (hop_at >= scan->req.n_channels) {
		hop_end(false);
		return;
	}
	cfg80211_chandef_create(&hw->conf.chandef, channel(scan->req.channels[hop_at++]->center_freq), NL80211_CHAN_NO_HT);
	if (ops->config(hw, IEEE80211_CONF_CHANGE_CHANNEL)) {
		hop_end(true);
		return;
	}
	schedule_delayed_work(&hop, msecs_to_jiffies(DWELL_MS));
}
static int hop_start(void)
{
	if (!ops->sw_scan_start || !ops->sw_scan_complete || !ops->config)
		return -EOPNOTSUPP;
	home = hw->conf.chandef;
	hop_at = 0;
	hopping = true;
	INIT_DELAYED_WORK(&hop, hop_next);
	ops->sw_scan_start(hw, vif, vif->addr);
	hear_all(true);
	schedule_delayed_work(&hop, 0);
	return 0;
}

static void release_scan(void)
{
	struct ieee80211_scan_request *request = scan;
	struct ieee80211_channel *channels = scan_channels;
	scan = NULL;
	scan_channels = NULL;
	lx_free(request);
	lx_free(channels);
}

void wlan_close(void)
{
	lx_firmware_closing(true);
	hop_end(true);
	wlan_leave();
	if (vif) {
		ops->remove_interface(hw, vif);
		free_txq(vif->txq); lx_free(vif); vif = NULL;
	}
	if (started)
		ops->stop(hw, false);
	started = false;
	if (driver)
		driver->remove(&pci);
	/* A timed-out scan may never complete. Keep its storage available
	 * to the vendor through remove, then allow the next open to scan. */
	release_scan();
	driver = NULL;
	lx_firmware_closing(false);
}

/* ---- scan: receive only, so no probe request leaves the antenna ---- */
int wlan_scan(void)
{
	int n = 0, at = 0, r;
	if (!vif || scan || !ops->hw_scan)
		return -EBUSY;
	for (int b = 0; b < NUM_NL80211_BANDS; b++)
		if (hw->wiphy->bands[b])
			n += hw->wiphy->bands[b]->n_channels;
	scan = lx_alloc(sizeof(*scan) + n * sizeof(scan->req.channels[0]));
	scan_channels = kcalloc(n, sizeof(*scan_channels), 0);
	if (!scan || !scan_channels) {
		r = -ENOMEM;
		goto out;
	}
	for (int b = 0; b < NUM_NL80211_BANDS; b++) {
		struct ieee80211_supported_band *s = hw->wiphy->bands[b];
		for (int i = 0; s && i < s->n_channels; i++) {
			/* No station on radar channels, so no time spent there. */
			if (s->channels[i].flags & (IEEE80211_CHAN_DISABLED | IEEE80211_CHAN_RADAR))
				continue;
			scan_channels[at] = s->channels[i];
			scan_channels[at].flags |= IEEE80211_CHAN_NO_IR;
			scan->req.channels[at] = &scan_channels[at];
			at++;
		}
	}
	scan->req.n_channels = at;
	memset(scan->req.bssid, 0xff, 6);
	memcpy(scan->req.mac_addr, vif->addr, 6);
	r = ops->hw_scan(hw, vif, scan);
	/* A positive answer asks for the scan without firmware. */
	if (r > 0)
		r = hop_start();
	if (!r)
		return 0;
out:
	release_scan();
	return r;
}
void wlan_scan_cancel(void)
{
	if (hopping)
		hop_end(true);
	else if (scan && ops->cancel_hw_scan)
		ops->cancel_hw_scan(hw, vif);
}
void ieee80211_scan_completed(struct ieee80211_hw *h, struct cfg80211_scan_info *info)
{
	if (!scan || h != hw)
		return;
	release_scan();
	host_scan_done(info->aborted);
}

/* ---- association ---- */
static struct ieee80211_channel *channel(u16 mhz)
{
	for (int b = 0; b < NUM_NL80211_BANDS; b++) {
		struct ieee80211_supported_band *s = hw->wiphy->bands[b];
		for (int i = 0; s && i < s->n_channels; i++)
			if (s->channels[i].center_freq == mhz)
				return &s->channels[i];
	}
	return NULL;
}
static bool permitted(struct ieee80211_channel *c)
{
	if (c->flags & (IEEE80211_CHAN_DISABLED | IEEE80211_CHAN_RADAR))
		return false;
	return !(c->flags & IEEE80211_CHAN_NO_IR) || test_bit(c - hw->wiphy->bands[c->band]->channels, heard[c->band]);
}
static int advance(enum ieee80211_sta_state next)
{
	int r = 0;
	if (ops->sta_state) {
		r = ops->sta_state(hw, vif, sta, state, next);
	} else if (state == IEEE80211_STA_AUTH && next == IEEE80211_STA_ASSOC) {
		/* These drivers learn of the peer once it is associated. */
		r = ops->sta_add(hw, vif, sta);
		added = !r;
	} else if (state == IEEE80211_STA_ASSOC && next == IEEE80211_STA_AUTH) {
		added = false;
		r = ops->sta_remove(hw, vif, sta);
	}
	if (!r)
		state = next;
	return r;
}
/* The peer as far as the driver has private data for it. */
static struct ieee80211_sta *known(void) { return sta && (ops->sta_state || added) ? sta : NULL; }
static void vif_changed(u64 what)
{
	if (ops->bss_info_changed)
		ops->bss_info_changed(hw, vif, &vif->bss_conf, what);
	else
		ops->vif_cfg_changed(hw, vif, what);
}
static void link_changed(u64 what)
{
	if (ops->bss_info_changed)
		ops->bss_info_changed(hw, vif, &vif->bss_conf, what);
	else
		ops->link_info_changed(hw, vif, &vif->bss_conf, what);
}
static void free_station(void)
{
	if (!sta)
		return;
	for (unsigned i = 0; i < ARRAY_SIZE(sta->txq); i++)
		free_txq(sta->txq[i]);
	lx_free(sta);
	sta = NULL;
	added = false;
}

static void release_channel(void)
{
	if (ops->unassign_vif_chanctx && vif->bss_conf.chanctx_conf)
		ops->unassign_vif_chanctx(hw, vif, &vif->bss_conf, context);
	vif->bss_conf.chanctx_conf = NULL;
	ops->remove_chanctx(hw, context);
}

int wlan_join(const struct wlan_bss *b)
{
	struct ieee80211_channel *c = hw ? channel(b->mhz) : NULL;
	int r = -ENOMEM;

	if (!vif || sta || context || scan)
		return -EBUSY;
	if (!c || !permitted(c))
		return -EPERM;
	bool five = c->band != NL80211_BAND_2GHZ;
	context = lx_alloc(sizeof(*context) + hw->chanctx_data_size);
	sta = lx_alloc(sizeof(*sta) + hw->sta_data_size);
	if (!context || !sta)
		goto free_join;
	/* Reserve every queue before the first channel callback. */
	for (unsigned i = 0; i < ARRAY_SIZE(sta->txq); i++)
		if (!(sta->txq[i] = new_txq(sta, i)))
			goto free_join;
	cfg80211_chandef_create(&context->def, c, NL80211_CHAN_NO_HT);
	context->min_def = context->def;
	context->rx_chains_static = context->rx_chains_dynamic = 1;
	struct ieee80211_bss_conf previous = vif->bss_conf;
	struct ieee80211_vif_cfg previous_cfg = vif->cfg;
	struct cfg80211_chan_def configured = hw->conf.chandef;
	vif->bss_conf.chanreq.oper = context->def;
	r = ops->add_chanctx(hw, context);
	if (r)
		goto restore_channel;
	vif->bss_conf.chanctx_conf = context;
	if (ops->assign_vif_chanctx) {
		r = ops->assign_vif_chanctx(hw, vif, &vif->bss_conf, context);
		if (r) {
			vif->bss_conf.chanctx_conf = NULL;
			ops->remove_chanctx(hw, context);
			goto restore_channel;
		}
	}
	memcpy(vif->cfg.ap_addr, b->bssid, 6);
	memcpy(vif->cfg.ssid, b->ssid, 32);
	vif->cfg.ssid_len = b->ssid_length;
	vif->bss_conf.beacon_int = b->beacon_interval;
	vif->bss_conf.dtim_period = b->dtim_period;
	vif->bss_conf.basic_rates = five ? b->basic_rates >> 4 : b->basic_rates;
	vif->bss_conf.use_short_slot = true;
	memcpy(sta->addr, b->bssid, 6);
	memcpy(sta->deflink.addr, b->bssid, 6);
	sta->deflink.sta = sta;
	sta->link[0] = &sta->deflink;
	sta->cur = &sta->deflink.agg;
	sta->deflink.supp_rates[c->band] = five ? b->rates >> 4 : b->rates;
	sta->deflink.rx_nss = 1;
	/* Channel access of a station without QoS: DIFS and the contention
	 * windows of 802.11 for every queue. */
	for (int ac = 0; ac < IEEE80211_NUM_ACS && ops->conf_tx; ac++) {
		struct ieee80211_tx_queue_params access = { .aifs = 2, .cw_min = b->rates & 0xff0 ? 15 : 31, .cw_max = 1023 };
		r = ops->conf_tx(hw, vif, 0, ac, &access);
		if (r)
			goto fail;
	}
	state = IEEE80211_STA_NOTEXIST;
	r = advance(IEEE80211_STA_NONE);
	if (r)
		goto fail;
	link_changed(BSS_CHANGED_BSSID | BSS_CHANGED_BASIC_RATES | BSS_CHANGED_BEACON_INT);
	/* Calibrates the radio for the channel before the first frame. */
	if (ops->mgd_prepare_tx) {
		struct ieee80211_prep_tx_info info = { 0 };
		ops->mgd_prepare_tx(hw, vif, &info);
	}
	return 0;
fail:
	/* No station or BSSID was announced. Undo only the channel binding. */
	release_channel();
restore_channel:
	vif->cfg = previous_cfg;
	vif->bss_conf = previous;
	hw->conf.chandef = configured;
free_join:
	free_station();
	lx_free(context);
	context = NULL;
	return r;
}
int wlan_associated(u16 aid)
{
	int r;
	if (!sta || state != IEEE80211_STA_NONE)
		return -EINVAL;
	sta->aid = vif->cfg.aid = aid;
	if ((r = advance(IEEE80211_STA_AUTH)) || (r = advance(IEEE80211_STA_ASSOC))) {
		/* Keep the last accepted state for leave, but no association ID. */
		sta->aid = vif->cfg.aid = 0;
		return r;
	}
	vif->cfg.assoc = true;
	vif_changed(BSS_CHANGED_ASSOC);
	link_changed(BSS_CHANGED_ERP_SLOT | BSS_CHANGED_BEACON_INFO | BSS_CHANGED_CQM);
	return 0;
}
int wlan_authorized(void) { return sta && state == IEEE80211_STA_ASSOC ? advance(IEEE80211_STA_AUTHORIZED) : -EINVAL; }
void wlan_leave(void)
{
	if (sta) {
		/* Let a farewell frame out before the queues close. */
		if (state >= IEEE80211_STA_NONE && ops->flush)
			ops->flush(hw, vif, ~0u, false);
		if (state == IEEE80211_STA_AUTHORIZED)
			advance(IEEE80211_STA_ASSOC);
		if (state == IEEE80211_STA_ASSOC)
			advance(IEEE80211_STA_AUTH);
		/* Withdraw the published association even if the driver refused a downgrade. */
		if (vif->cfg.assoc) {
			vif->cfg.assoc = false;
			sta->aid = vif->cfg.aid = 0;
			vif_changed(BSS_CHANGED_ASSOC);
		}
		if (state == IEEE80211_STA_AUTH)
			advance(IEEE80211_STA_NONE);
		if (state == IEEE80211_STA_NONE)
			advance(IEEE80211_STA_NOTEXIST);
		free_station();
	}
	if (context) {
		memset(vif->cfg.ap_addr, 0, 6);
		link_changed(BSS_CHANGED_BSSID);
		release_channel();
		lx_free(context);
		context = NULL;
	}
}

/* ---- frames ---- */
int wlan_send(const u8 *mpdu, u32 n, u32 cookie)
{
	const struct ieee80211_hdr *h = (const void *)mpdu;
	struct sk_buff *s;
	if (!sta || n < 24 || n > 2304 + 64)
		return -EINVAL;
	s = lx_skb_alloc(n + 64, hw->extra_tx_headroom + 128);
	if (!s)
		return -ENOMEM;
	skb_put_data(s, mpdu, n);
	skb_reset_mac_header(s);
	bool data = ieee80211_is_data(h->frame_control);
	s->priority = data ? 0 : 7;
	s->queue_mapping = data ? IEEE80211_AC_BE : IEEE80211_AC_VO;
	s->network_header = s->transport_header = s->mac_header + ieee80211_hdrlen(h->frame_control);
	s->cookie = cookie;
	struct ieee80211_tx_info *i = IEEE80211_SKB_CB(s);
	i->band = context->def.chan->band;
	i->control.vif = vif;
	if (cookie)
		i->flags |= IEEE80211_TX_CTL_REQ_TX_STATUS;
	if (i->band != NL80211_BAND_2GHZ)
		i->flags |= IEEE80211_TX_CTL_NO_CCK_RATE;
	struct ieee80211_tx_control control = { .sta = known() };
	ops->tx(hw, &control, s);
	return 0;
}
void ieee80211_tx_status_ni(struct ieee80211_hw *h, struct sk_buff *s)
{
	if (s->cookie) {
		u32 cookie = s->cookie;
		s->cookie = 0;
		host_sent(cookie, IEEE80211_SKB_CB(s)->flags & IEEE80211_TX_STAT_ACK);
	}
	lx_skb_free(s);
}
void ieee80211_free_txskb(struct ieee80211_hw *h, struct sk_buff *s)
{
	lx_skb_free(s);
}
void ieee80211_rx_napi(struct ieee80211_hw *h, struct ieee80211_sta *peer, struct sk_buff *s, struct napi_struct *n)
{
	struct ieee80211_rx_status *r = IEEE80211_SKB_RXCB(s);
	u32 fcs = flag("RX_INCLUDES_FCS", false) ? 4 : 0;
	if (s->len >= 24 + fcs && !(r->flag & RX_FLAG_FAILED_FCS_CRC)) {
		const struct ieee80211_hdr *m = (const void *)s->data;
		if (ieee80211_is_beacon(m->frame_control) && r->band < NUM_NL80211_BANDS) {
			struct ieee80211_channel *c = channel(r->freq);
			if (c)
				set_bit(c - hw->wiphy->bands[c->band]->channels, heard[c->band]);
		}
		host_frame(s->data, s->len - fcs, r->freq, r->signal, r->flag & RX_FLAG_DECRYPTED);
	}
	lx_skb_free(s);
}

/* ---- queries and events ---- */
struct ieee80211_sta *ieee80211_find_sta(struct ieee80211_vif *v, const u8 *a) { return known() && ether_addr_equal(sta->addr, a) ? sta : NULL; }
struct ieee80211_sta *ieee80211_find_sta_by_ifaddr(struct ieee80211_hw *h, const u8 *peer, const u8 *local)
{
	if (!vif || h != hw || !peer || (local && !ether_addr_equal(local, vif->addr)))
		return NULL;
	return ieee80211_find_sta(vif, peer);
}
void ieee80211_iterate_active_interfaces_atomic(struct ieee80211_hw *h, u32 f, void (*fn)(void *, u8 *, struct ieee80211_vif *), void *d) { if (vif) fn(d, vif->addr, vif); }
void ieee80211_iterate_stations_atomic(struct ieee80211_hw *h, void (*fn)(void *, struct ieee80211_sta *), void *d) { if (known()) fn(d, sta); }
void ieee80211_iter_keys_rcu(struct ieee80211_hw *h, struct ieee80211_vif *v, void (*fn)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, struct ieee80211_key_conf *, void *), void *d) { }
void ieee80211_connection_loss(struct ieee80211_vif *v) { host_link_lost(false); }
void ieee80211_beacon_loss(struct ieee80211_vif *v) { host_link_lost(false); }
void ieee80211_restart_hw(struct ieee80211_hw *h) { lx_log(1, "wlan: driver asks for a restart\n"); host_link_lost(true); }
void ieee80211_cqm_rssi_notify(struct ieee80211_vif *v, int e, s32 l, gfp_t g) { }
void ieee80211_ready_on_channel(struct ieee80211_hw *h) { }
void ieee80211_remain_on_channel_expired(struct ieee80211_hw *h) { }
void ieee80211_stop_queues(struct ieee80211_hw *h) { }
void ieee80211_wake_queues(struct ieee80211_hw *h) { }
/* Frames go through the direct path, so the software queues stay empty. */
struct sk_buff *ieee80211_tx_dequeue_ni(struct ieee80211_hw *h, struct ieee80211_txq *q) { return skb_dequeue(&q->queue); }
void ieee80211_txq_schedule_start(struct ieee80211_hw *h, u8 ac) { }
struct ieee80211_txq *ieee80211_next_txq(struct ieee80211_hw *h, u8 ac) { return NULL; }
void ieee80211_return_txq(struct ieee80211_hw *h, struct ieee80211_txq *q, bool force) { }
void ieee80211_schedule_txq(struct ieee80211_hw *h, struct ieee80211_txq *q) { }
void ieee80211_txq_get_depth(struct ieee80211_txq *q, unsigned long *frames, unsigned long *bytes) { if (frames) *frames = q->queue.qlen; if (bytes) *bytes = 0; }
int ieee80211_start_tx_ba_session(struct ieee80211_sta *s, u16 tid, u16 t) { return -EOPNOTSUPP; }
int ieee80211_stop_tx_ba_session(struct ieee80211_sta *s, u16 tid) { return -EOPNOTSUPP; }
void ieee80211_stop_tx_ba_cb_irqsafe(struct ieee80211_vif *v, const u8 *a, u16 tid) { }

static struct sk_buff *control_frame(u16 fc, u32 length)
{
	struct sk_buff *s = lx_skb_alloc(length + 64, hw->extra_tx_headroom + 64);
	if (s) {
		struct ieee80211_hdr_3addr *h = skb_put_zero(s, length);
		h->frame_control = fc;
	}
	return s;
}
struct sk_buff *ieee80211_nullfunc_get(struct ieee80211_hw *h, struct ieee80211_vif *v, int link, bool qos)
{
	struct sk_buff *s = control_frame(IEEE80211_FTYPE_DATA | (qos ? IEEE80211_STYPE_QOS_NULLFUNC : IEEE80211_STYPE_NULLFUNC) | IEEE80211_FCTL_TODS, qos ? 26 : 24);
	if (s) {
		struct ieee80211_hdr_3addr *m = (void *)s->data;
		memcpy(m->addr1, v->cfg.ap_addr, 6); memcpy(m->addr2, v->addr, 6); memcpy(m->addr3, v->cfg.ap_addr, 6);
	}
	return s;
}
struct sk_buff *ieee80211_pspoll_get(struct ieee80211_hw *h, struct ieee80211_vif *v)
{
	struct sk_buff *s = control_frame(IEEE80211_FTYPE_CTL | IEEE80211_STYPE_PSPOLL, 16);
	if (s) {
		struct ieee80211_hdr_3addr *m = (void *)s->data;
		m->duration_id = cpu_to_le16(v->cfg.aid | 0xc000);
		memcpy(m->addr1, v->cfg.ap_addr, 6); memcpy(m->addr2, v->addr, 6);
	}
	return s;
}
struct sk_buff *ieee80211_probereq_get(struct ieee80211_hw *h, const u8 *own, const u8 *ssid, size_t n, size_t tail)
{
	struct sk_buff *s = lx_skb_alloc(26 + n + tail + 64, h->extra_tx_headroom + 64);
	if (s) {
		struct ieee80211_hdr_3addr *m = skb_put_zero(s, 24);
		m->frame_control = IEEE80211_FTYPE_MGMT | IEEE80211_STYPE_PROBE_REQ;
		memset(m->addr1, 0xff, 6); memcpy(m->addr2, own, 6); memset(m->addr3, 0xff, 6);
		skb_put_u8(s, WLAN_EID_SSID); skb_put_u8(s, n);
		if (n)
			skb_put_data(s, ssid, n);
	}
	return s;
}
u32 lx_bitrate(struct rate_info *r)
{
	/* Data subcarriers, bits and coding per 802.11, one symbol per 4 us
	 * for HT and VHT and 13.6 us for HE and EHT. */
	static const u16 legacy[] = { 52, 108, 234, 468, 996 }, wide[] = { 234, 468, 980, 1960, 3920 };
	static const u16 bits6[] = { 3, 6, 9, 12, 18, 24, 27, 30, 36, 40, 45, 50, 54, 60 };
	int w = r->bw == RATE_INFO_BW_40 ? 1 : r->bw == RATE_INFO_BW_80 ? 2 : r->bw == RATE_INFO_BW_160 ? 3 : r->bw == RATE_INFO_BW_320 ? 4 : 0;
	int mcs = r->mcs, nss = r->nss ? r->nss : 1;
	if (r->flags & RATE_INFO_FLAGS_MCS) { nss = mcs / 8 + 1; mcs %= 8; }
	if (!(r->flags & (RATE_INFO_FLAGS_MCS | RATE_INFO_FLAGS_VHT_MCS | RATE_INFO_FLAGS_HE_MCS | RATE_INFO_FLAGS_EHT_MCS)))
		return r->legacy;
	if (mcs >= (int)ARRAY_SIZE(bits6))
		return 0;
	if (r->flags & (RATE_INFO_FLAGS_HE_MCS | RATE_INFO_FLAGS_EHT_MCS))
		return (u32)wide[w] * bits6[mcs] * nss * 100 / 6 / 136;
	return (u32)legacy[min(w, 4)] * bits6[mcs] * nss * 10 / 6 / (r->flags & RATE_INFO_FLAGS_SHORT_GI ? 36 : 40);
}
