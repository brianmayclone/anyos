// SPDX-License-Identifier: MIT
/* Access point without a radio. The key exchange and SAE are those of
 * hostapd, which is fetched and built outside the repository. Frames are 802.11
 * MPDUs without FCS on stdin and stdout, each after its length (16 bits,
 * little endian). What happens is told on stderr. */
#include "utils/includes.h"
#include "utils/common.h"
#include "utils/eloop.h"
#include "utils/wpabuf.h"
#include "common/defs.h"
#include "common/ieee802_11_defs.h"
#include "common/sae.h"
#include "common/wpa_common.h"
#include "crypto/aes_wrap.h"
#include "crypto/random.h"
#include "crypto/sha1.h"
#include "ap/wpa_auth.h"

#define TELL(...) fprintf(stderr, __VA_ARGS__)
static const u8 AP[6] = {6, 0xde, 0xca, 0xfb, 0xad, 2};
static const u8 ALL[6] = {255, 255, 255, 255, 255, 255};
static const u8 EAPOL_SNAP[8] = {0xaa, 0xaa, 3, 0, 0, 0, 0x88, 0x8e};
static const u8 RATES[] = {1, 8, 0x82, 0x84, 0x8b, 0x96, 12, 18, 24, 36};
static const char *SSID = "anyOS Bench", *password, *ending;
static struct wpa_auth_config conf;
static struct wpa_authenticator *wa;
static struct wpa_state_machine *sm;
static struct sae_data sae;
static struct sae_pt *pt;
static u8 STA[6], psk[32];
static int token, comeback, lose, attacks, twice, authorized, deaf;
static u16 seq;

static void put_le48(u8 *to, u64 n)
{
	for (int i = 0; i < 6; i++)
		to[i] = n >> (8 * i);
}
struct key { u8 bytes[32]; int set; u64 tx, rx; };
static struct key pair, group[8]; /* 1 to 3 data, 4 and 5 management */
static int group_now, igtk_now;

/* ---- frames ---- */
static void put(const u8 *f, size_t n)
{
	static int count;
	u8 b[2400];
	if (deaf || (f[0] != 0x80 && lose && ++count % lose == 0))
		return;
	WPA_PUT_LE16(b, n);
	memcpy(b + 2, f, n);
	if (write(1, b, n + 2) != (ssize_t) n + 2)
		exit(3);
}
static size_t head(u8 *f, u8 kind, u8 flags, const u8 *to)
{
	f[0] = kind; f[1] = flags; f[2] = f[3] = 0;
	memcpy(f + 4, to, 6); memcpy(f + 10, AP, 6); memcpy(f + 16, AP, 6);
	WPA_PUT_LE16(f + 22, seq << 4);
	seq = (seq + 1) & 4095;
	return 24;
}
static int is_management(const u8 *f) { return (f[0] & 12) == 0; }
static void ccm_input(const u8 *f, u64 pn, u8 *nonce, u8 *aad)
{
	nonce[0] = is_management(f) ? 0x10 : 0;
	memcpy(nonce + 1, f + 10, 6);
	for (int i = 0; i < 6; i++)
		nonce[7 + i] = pn >> (40 - 8 * i);
	aad[0] = is_management(f) ? f[0] : f[0] & 0x8f;
	aad[1] = f[1] & 0xc7;
	memcpy(aad + 2, f + 4, 18);
	aad[20] = f[22] & 15; aad[21] = 0;
}
static void put_sealed(struct key *k, int id, u8 kind, const u8 *to, const u8 *body, size_t n)
{
	u8 f[2300], nonce[13], aad[22];
	size_t h = head(f, kind, is_management(&kind) ? 0x40 : 0x42, to);
	u64 pn = ++k->tx;
	f[24] = pn; f[25] = pn >> 8; f[26] = 0; f[27] = 0x20 | id << 6;
	for (int i = 0; i < 4; i++)
		f[28 + i] = pn >> (16 + 8 * i);
	ccm_input(f, pn, nonce, aad);
	aes_ccm_ae(k->bytes, 16, nonce, 8, body, n, aad, 22, f + h + 8, f + h + 8 + n);
	put(f, h + 16 + n);
}
/* Returns the length of the plain body. */
static int open_sealed(const u8 *f, size_t n, u8 *body)
{
	u8 nonce[13], aad[22];
	u64 pn = 0;
	if (!pair.set || n < 40)
		return -1;
	for (int i = 0; i < 4; i++)
		pn |= (u64) f[28 + i] << (16 + 8 * i);
	pn |= f[24] | f[25] << 8;
	if (pn <= pair.rx) {
		TELL("AP: REPLAY\n");
		return -1;
	}
	ccm_input(f, pn, nonce, aad);
	if (aes_ccm_ad(pair.bytes, 16, nonce, 8, f + 32, n - 40, aad, 22, f + n - 8, body)) {
		TELL("AP: BAD FRAME\n");
		return -1;
	}
	pair.rx = pn;
	return n - 40;
}
/* Management frame to everyone with its code, which may be wrong */
static void put_group_deauth(int genuine)
{
	struct key *k = &group[igtk_now];
	u8 f[64], text[64], mic[16];
	size_t n = head(f, 0xc0, 0, ALL);
	WPA_PUT_LE16(f + n, 7);
	u8 *e = f + n + 2;
	memset(e, 0, 18);
	e[0] = 76; e[1] = 16; e[2] = igtk_now;
	put_le48(e + 4, ++k->tx);
	text[0] = f[0]; text[1] = 0;
	memcpy(text + 2, f + 4, 18);
	memcpy(text + 20, f + 24, 20);
	omac1_aes_128(k->bytes, text, 40, mic);
	memcpy(e + 10, mic, 8);
	e[10] ^= !genuine;
	put(f, n + 20);
}
static void put_deauth(void)
{
	u8 f[32];
	size_t n = head(f, 0xc0, 0, STA);
	WPA_PUT_LE16(f + n, 6);
	put(f, n + 2);
}

/* ---- after the exchange ---- */
static void broadcast(void *e, void *u)
{
	u8 body[64] = {0xaa, 0xaa, 3, 0, 0, 0, 8, 6};
	if (group_now && conf.wpa_group == WPA_CIPHER_CCMP)
		put_sealed(&group[group_now], group_now, 8, ALL, body, sizeof body);
	eloop_register_timeout(0, 100000, broadcast, NULL, NULL);
}
static void attack(void *e, void *u)
{
	u8 f[32];
	size_t n = head(f, 0xc0, 0, ALL);
	WPA_PUT_LE16(f + n, 7);
	put(f, n + 2);
	put_group_deauth(0);
	put_deauth();
	/* The same question from the genuine access point */
	const u8 ask[4] = {8, 0, 0x5a, 0xa5};
	put_sealed(&pair, 0, 0xd0, STA, ask, 4);
}
static void finish(void *e, void *u)
{
	const u8 reason[2] = {7, 0};
	if (!strcmp(ending, "unicast"))
		put_sealed(&pair, 0, 0xc0, STA, reason, 2);
	else if (!strcmp(ending, "group"))
		put_group_deauth(1);
	else { /* a new start without the old sessions */
		pair.set = 0;
		put_deauth();
	}
	TELL("AP: ENDS\n");
}

/* ---- what hostapd asks for ---- */
static void on_log(void *c, const u8 *a, logger_level l, const char *t) { TELL("AP: %s\n", t); }
static void on_disconnect(void *c, const u8 *a, u16 reason)
{
	TELL("AP: DISCONNECT %u\n", reason);
	put_deauth();
}
static void on_psk_failure(void *c, const u8 *a) { TELL("AP: WRONG KEY\n"); }
static void set_eapol(void *c, const u8 *a, wpa_eapol_variable v, int x)
{
	if (v != WPA_EAPOL_authorized || !x || authorized)
		return;
	authorized = 1;
	TELL("AP: AUTHORIZED\n");
	eloop_register_timeout(0, 100000, broadcast, NULL, NULL);
	if (attacks)
		eloop_register_timeout(0, 400000, attack, NULL, NULL);
	if (ending)
		eloop_register_timeout(1, 500000, finish, NULL, NULL);
}
static int get_eapol(void *c, const u8 *a, wpa_eapol_variable v)
{
	return v == WPA_EAPOL_keyAvailable || v == WPA_EAPOL_keyRun ? 1 : -1;
}
static const u8 *get_psk(void *c, const u8 *a, const u8 *p, const u8 *prev, size_t *n, int *vlan)
{
	if (vlan) *vlan = 0;
	if (n) *n = 32;
	if (prev) return NULL;
	return sm && wpa_auth_uses_sae(sm) ? sae.pmk : psk;
}
static int set_key(void *c, int vlan, enum wpa_alg alg, const u8 *a, int i, u8 *k, size_t n, enum key_flag f)
{
	struct key *to = f & KEY_FLAG_PAIRWISE ? &pair : i > 0 && i < 8 ? &group[i] : NULL;
	if (!to || !k || !n || n > 32)
		return 0;
	memset(to, 0, sizeof *to);
	memcpy(to->bytes, k, n);
	to->set = 1;
	if (to != &pair) {
		*(i > 3 ? &igtk_now : &group_now) = i;
		TELL("AP: GROUP KEY %d\n", i);
	}
	return 0;
}
static int get_seqnum(void *c, const u8 *a, int i, u8 *s)
{
	memset(s, 0, 8);
	if (i > 0 && i < 8)
		put_le48(s, group[i].tx);
	return 0;
}
static int send_eapol(void *c, const u8 *a, const u8 *d, size_t n, int encrypt)
{
	u8 b[2048];
	memcpy(b, EAPOL_SNAP, 8);
	memcpy(b + 8, d, n);
	for (int i = 0; i <= twice; i++) {
		if (encrypt && pair.set) {
			put_sealed(&pair, 0, 8, STA, b, n + 8);
		} else {
			u8 f[2100];
			size_t h = head(f, 8, 2, STA);
			memcpy(f + h, b, n + 8);
			put(f, h + n + 8);
		}
	}
	return 0;
}
static int one(void *c) { return 1; }
static int each_sta(void *c, int (*cb)(struct wpa_state_machine *, void *), void *x) { return sm ? cb(sm, x) : 0; }
static int each_auth(void *c, int (*cb)(struct wpa_authenticator *, void *), void *x) { return cb(wa, x); }
static int drv_flags(void *c, u64 *a, u64 *b) { if (a) *a = 0; if (b) *b = 0; return 0; }

/* ---- what the station sends ---- */
static size_t elements(u8 *f)
{
	size_t n = 0, len;
	const u8 *w = wpa_auth_get_wpa_ie(wa, &len);
	f[n++] = 0; f[n++] = strlen(SSID);
	memcpy(f + n, SSID, strlen(SSID)); n += strlen(SSID);
	memcpy(f + n, RATES, sizeof RATES); n += sizeof RATES;
	f[n++] = 3; f[n++] = 1; f[n++] = 3;
	memcpy(f + n, w, len);
	return n + len;
}
static void beacon(void *e, void *u)
{
	u8 f[512] = {0};
	size_t n = head(f, 0x80, 0, ALL) + 8;
	WPA_PUT_LE16(f + n, 100); WPA_PUT_LE16(f + n + 2, 0x0411);
	n += 4;
	put(f, n + elements(f + n));
	eloop_register_timeout(0, 102400, beacon, NULL, NULL);
}
static void put_auth(u16 alg, u16 number, u16 status, const u8 *body, size_t n)
{
	u8 f[1100];
	size_t h = head(f, 0xb0, 0, STA);
	WPA_PUT_LE16(f + h, alg); WPA_PUT_LE16(f + h + 2, number); WPA_PUT_LE16(f + h + 4, status);
	if (n) memcpy(f + h + 6, body, n);
	put(f, h + 6 + n);
}
static void on_sae(u16 number, u16 status, const u8 *b, size_t n)
{
	static const u8 TOKEN[32] = "anyos-token";
	int h2e = status == 126, groups[] = {19, 0}, ok;
	const u8 *t = NULL;
	size_t tn = 0;
	if (number == 1) {
		struct wpabuf *out = wpabuf_alloc(600);
		sae_clear_data(&sae);
		sae.akmp = WPA_KEY_MGMT_SAE;
		u16 r = sae_parse_commit(&sae, b, n, &t, &tn, groups, h2e, NULL);
		TELL("AP: SAE commit, h2e %d, result %u, token %zu\n", h2e, r, tn);
		if (r && r != 65535)
			return put_auth(3, 1, r, NULL, 0);
		if (token && (tn != sizeof TOKEN || memcmp(t, TOKEN, tn))) {
			wpabuf_put_le16(out, 19);
			if (h2e) {
				wpabuf_put_u8(out, 255); wpabuf_put_u8(out, 1 + sizeof TOKEN);
				wpabuf_put_u8(out, 93);
			}
			wpabuf_put_data(out, TOKEN, sizeof TOKEN);
			put_auth(3, 1, 76, wpabuf_head(out), wpabuf_len(out));
			wpabuf_free(out);
			return;
		}
		ok = h2e ? !sae_prepare_commit_pt(&sae, pt, AP, STA, NULL, NULL)
			 : !sae_prepare_commit(AP, STA, (const u8 *) password, strlen(password), &sae);
		if (!ok || sae_process_commit(&sae) || sae_write_commit(&sae, out, NULL, NULL)) {
			TELL("AP: SAE FAILED\n");
			exit(2);
		}
		sae.state = SAE_CONFIRMED;
		put_auth(3, 1, status, wpabuf_head(out), wpabuf_len(out));
		wpabuf_free(out);
	} else if (number == 2 && sae.state == SAE_CONFIRMED && sae.tmp) {
		if (sae_check_confirm(&sae, b, n, NULL)) {
			TELL("AP: SAE WRONG PASSWORD\n");
			return put_auth(3, 2, 15, NULL, 0);
		}
		struct wpabuf *out = wpabuf_alloc(100);
		sae_write_confirm(&sae, out);
		put_auth(3, 2, 0, wpabuf_head(out), wpabuf_len(out));
		wpabuf_free(out);
		TELL("AP: SAE ACCEPTED\n");
	}
}
static void on_associate(const u8 *f, size_t n)
{
	const u8 *p = f + 28, *end = f + n, *rsn = NULL, *rsnxe = NULL;
	u8 r[256];
	for (; p + 2 <= end && p + 2 + p[1] <= end; p += 2 + p[1]) {
		if (p[0] == 48) rsn = p;
		if (p[0] == 244) rsnxe = p;
	}
	size_t h = head(r, 0x10, 0, STA);
	r[h++] = 0x11; r[h++] = 4;
	if (!rsn || comeback) {
		static const u8 later[] = {30, 0, 0, 0, 56, 5, 3, 200, 0, 0, 0};
		TELL("AP: LATER\n");
		comeback = 0;
		memcpy(r + h, later, sizeof later);
		return put(r, h + sizeof later);
	}
	if (sm) wpa_auth_sta_deinit(sm);
	sm = wpa_auth_sta_init(wa, STA, NULL);
	if (sae.pmk_len) {
		wpa_auth_set_auth_alg(sm, WLAN_AUTH_SAE);
		wpa_auth_pmksa_add_sae(wa, STA, sae.pmk, sae.pmk_len, sae.pmkid, sae.akmp);
	}
	enum wpa_validate_result v = wpa_validate_wpa_ie(wa, sm, 2422, rsn, rsn[1] + 2,
		rsnxe, rsnxe ? rsnxe[1] + 2 : 0, NULL, 0, NULL, 0, NULL);
	TELL("AP: ELEMENT CHECK %d, akm %x\n", v, v ? 0 : wpa_auth_sta_key_mgmt(sm));
	WPA_PUT_LE16(r + h, v ? 40 : 0); h += 2;
	r[h++] = 1; r[h++] = 0xc0;
	memcpy(r + h, RATES, sizeof RATES);
	put(r, h + sizeof RATES);
	if (v) return;
	memset(&pair, 0, sizeof pair);
	wpa_auth_sm_event(sm, WPA_ASSOC);
	wpa_auth_sta_associated(wa, sm);
}
static void on_body(const u8 *f, u8 *b, size_t n, int sealed)
{
	if (n > 8 && !memcmp(b, EAPOL_SNAP, 8)) {
		TELL("AP: EAPOL %s\n", sealed ? "sealed" : "plain");
		wpa_receive(wa, sm, b + 8, n - 8);
	} else if (!sealed) {
		TELL("AP: PLAIN DATA\n");
	} else {
		put_sealed(&pair, 0, 8, STA, b, n);
	}
}
static void got(const u8 *f, size_t n)
{
	u8 b[2400];
	int m;
	if (n < 24 || memcmp(f + 4, AP, 6))
		return;
	if (f[0] == 0xb0 && n >= 30) {
		memcpy(STA, f + 10, 6);
		if (WPA_GET_LE16(f + 24) == 3)
			on_sae(WPA_GET_LE16(f + 26), WPA_GET_LE16(f + 28), f + 30, n - 30);
		else
			put_auth(0, 2, 0, NULL, 0);
	} else if (f[0] == 0 && n > 28) {
		on_associate(f, n);
	} else if (f[0] == 8 && sm) {
		m = f[1] & 0x40 ? open_sealed(f, n, b) : (int) n - 24;
		if (m <= 0) return;
		if (!(f[1] & 0x40)) memcpy(b, f + 24, m);
		on_body(f, b, m, f[1] & 0x40);
	} else if (f[0] == 0xd0 || f[0] == 0xc0) {
		int sealed = f[1] & 0x40;
		m = sealed ? open_sealed(f, n, b) : -1;
		if (sealed && m < 0) TELL("AP: UNREADABLE\n");
		if (f[0] == 0xc0) {
			TELL("AP: STATION LEFT %s\n", m == 2 ? "sealed" : sealed ? "with an unknown key" : "plain");
		} else if (m == 4 && b[0] == 8 && b[1] == 0) {
			TELL("AP: ASKED\n");
			b[1] = 1;
			put_sealed(&pair, 0, 0xd0, STA, b, 4);
		} else if (m == 4 && b[0] == 8 && b[1] == 1 && b[2] == 0x5a && b[3] == 0xa5) {
			TELL("AP: ANSWERED\n");
		}
	}
}
static void readable(int s, void *e, void *u)
{
	static u8 b[16384];
	static size_t have;
	ssize_t r = read(s, b + have, sizeof b - have);
	if (r <= 0) exit(0);
	have += r;
	while (have >= 2) {
		size_t n = WPA_GET_LE16(b);
		if (n > 2300) exit(3);
		if (have < n + 2) return;
		got(b + 2, n);
		memmove(b, b + 2 + n, have -= n + 2);
	}
}

int main(int c, char **v)
{
	static struct wpa_auth_callbacks cb;
	int groups[] = {19, 0};
	password = getenv("AP_KEY");
	wpa_debug_level = getenv("AP_DEBUG") ? MSG_DEBUG : MSG_ERROR;
	wpa_debug_open_file("/dev/stderr");
	conf.wpa = WPA_PROTO_RSN;
	conf.wpa_key_mgmt = WPA_KEY_MGMT_PSK;
	conf.wpa_pairwise = conf.rsn_pairwise = conf.wpa_group = WPA_CIPHER_CCMP;
	conf.wpa_group_update_count = conf.wpa_pairwise_update_count = 4;
	conf.eapol_version = 2;
	conf.wmm_enabled = 1;
	conf.group_mgmt_cipher = WPA_CIPHER_AES_128_CMAC;
	conf.ssid_len = strlen(SSID);
	memcpy(conf.ssid, SSID, conf.ssid_len);
	for (int i = 1; i < c; i++) {
		const char *a = v[i];
		if (!strcmp(a, "pmf")) conf.ieee80211w = MGMT_FRAME_PROTECTION_OPTIONAL;
		else if (!strcmp(a, "mfp")) conf.ieee80211w = MGMT_FRAME_PROTECTION_REQUIRED;
		else if (!strcmp(a, "sha256")) conf.wpa_key_mgmt = WPA_KEY_MGMT_PSK_SHA256;
		else if (!strncmp(a, "mixed", 5)) {
			if (a[5]) conf.sae_pwe = SAE_PWE_BOTH; // mixed-both
			conf.wpa_key_mgmt |= WPA_KEY_MGMT_SAE;
			conf.ieee80211w = MGMT_FRAME_PROTECTION_OPTIONAL;
			conf.sae_require_mfp = 1;
		} else if (!strncmp(a, "sae", 3)) {
			conf.wpa_key_mgmt = WPA_KEY_MGMT_SAE;
			conf.ieee80211w = MGMT_FRAME_PROTECTION_REQUIRED;
			conf.sae_pwe = !strcmp(a, "sae-h2e") ? SAE_PWE_HASH_TO_ELEMENT
				: !strcmp(a, "sae-both") ? SAE_PWE_BOTH : SAE_PWE_HUNT_AND_PECK;
		} else if (!strcmp(a, "tkip")) {
			conf.wpa = WPA_PROTO_RSN | WPA_PROTO_WPA;
			conf.wpa_group = conf.wpa_pairwise = WPA_CIPHER_TKIP;
		} else if (!strcmp(a, "wpa")) {
			conf.wpa = WPA_PROTO_RSN | WPA_PROTO_WPA;
		} else if (!strcmp(a, "rekey")) conf.wpa_group_rekey = 1;
		else if (!strcmp(a, "token")) token = 1;
		else if (!strcmp(a, "later")) comeback = 1;
		else if (!strcmp(a, "attack")) attacks = 1;
		else if (!strcmp(a, "twice")) twice = 1;
		else if (!strncmp(a, "lose=", 5)) lose = atoi(a + 5);
		else if (!strncmp(a, "end=", 4)) ending = a + 4;
		else return 2;
	}
	eloop_init();
	random_init(NULL);
	if (strlen(password) == 64) hexstr2bin(password, psk, 32);
	else pbkdf2_sha1(password, (const u8 *) SSID, strlen(SSID), 4096, psk, 32);
	pt = sae_derive_pt(groups, (const u8 *) SSID, strlen(SSID), (const u8 *) password, strlen(password), NULL);
	cb.logger = on_log; cb.disconnect = on_disconnect; cb.psk_failure_report = on_psk_failure;
	cb.set_eapol = set_eapol; cb.get_eapol = get_eapol; cb.get_psk = get_psk; cb.set_key = set_key;
	cb.get_seqnum = get_seqnum; cb.send_eapol = send_eapol; cb.get_sta_count = one;
	cb.for_each_sta = each_sta; cb.for_each_auth = each_auth; cb.get_drv_flags = drv_flags;
	wa = wpa_init(AP, &conf, &cb, NULL);
	if (!wa || !pt) return 2;
	wpa_init_keys(wa);
	eloop_register_read_sock(0, readable, NULL, NULL);
	beacon(NULL, NULL);
	eloop_run();
	return 0;
}
