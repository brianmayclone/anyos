/* SPDX-License-Identifier: MIT
 * 802.11 definitions and the driver-facing station interface. Field layouts
 * and values that reach the air follow IEEE Std 802.11. Everything else is
 * local to anyOS and only shares names with the interface drivers expect. */
#pragma once
#include "device.h"
#include "timer.h"

#define ETH_ALEN 6
#define ETH_P_PAE 0x888e
#define ETH_P_IP 0x0800
#define ETH_P_ARP 0x0806
#define ETH_P_IPV6 0x86dd
#define IPPROTO_ICMP 1
#define IPPROTO_UDP 17
#define ARPOP_REPLY 2
struct arphdr { __be16 ar_hrd, ar_pro; u8 ar_hln, ar_pln; __be16 ar_op; };
static const u8 rfc1042_header[6] __attribute__((unused)) = { 0xaa, 0xaa, 0x03, 0, 0, 0 };
#define ARPHRD_ETHER 1
struct iphdr { u8 vihl, tos; __be16 tot_len, id, frag_off; u8 ttl, protocol; __sum16 check; __be32 saddr, daddr; };
struct udphdr { __be16 source, dest, len; __sum16 check; };
#define ip_hdr(s) ((struct iphdr *)skb_network_header(s))
#define udp_hdr(s) ((struct udphdr *)skb_transport_header(s))
static inline void ether_addr_copy(u8 *d, const u8 *s) { memcpy(d, s, 6); }
static inline bool ether_addr_equal(const u8 *a, const u8 *b) { return !memcmp(a, b, 6); }
static inline bool is_multicast_ether_addr(const u8 *a) { return a[0] & 1; }
static inline bool is_zero_ether_addr(const u8 *a) { return !(a[0] | a[1] | a[2] | a[3] | a[4] | a[5]); }
static inline bool is_broadcast_ether_addr(const u8 *a) { return (a[0] & a[1] & a[2] & a[3] & a[4] & a[5]) == 0xff; }
static inline bool is_valid_ether_addr(const u8 *a) { return !is_multicast_ether_addr(a) && !is_zero_ether_addr(a); }
static inline void eth_zero_addr(u8 *a) { memset(a, 0, 6); }
static inline void eth_broadcast_addr(u8 *a) { memset(a, 0xff, 6); }
static inline void eth_random_addr(u8 *a) { get_random_bytes(a, 6); a[0] = (a[0] & 0xfe) | 2; }
static inline void get_random_mask_addr(u8 *b, const u8 *a, const u8 *m) { get_random_bytes(b, 6); for (int i = 0; i < 6; i++) b[i] = (b[i] & ~m[i]) | (a[i] & m[i]); }

/* ---- frames ---- */
struct ieee80211_hdr { __le16 frame_control, duration_id; struct_group(addrs, u8 addr1[6]; u8 addr2[6]; u8 addr3[6];); __le16 seq_ctrl; u8 addr4[6]; } __packed __aligned(2);
struct ieee80211_hdr_3addr { __le16 frame_control, duration_id; u8 addr1[6], addr2[6], addr3[6]; __le16 seq_ctrl; } __packed __aligned(2);
struct ieee80211_qos_hdr { __le16 frame_control, duration_id; u8 addr1[6], addr2[6], addr3[6]; __le16 seq_ctrl, qos_ctrl; } __packed __aligned(2);
struct ieee80211_trigger { __le16 frame_control, duration; u8 ra[6], ta[6]; __le64 common_info; u8 variable[]; } __packed __aligned(2);
struct ieee80211_mgmt {
	__le16 frame_control, duration; u8 da[6], sa[6], bssid[6]; __le16 seq_ctrl;
	union {
		struct { __le64 timestamp; __le16 beacon_int, capab_info; u8 variable[]; } __packed beacon, probe_resp;
		struct { u8 category; union { struct { u8 action; u8 trans_id[2]; } __packed sa_query; } u; } __packed action;
	} u;
} __packed __aligned(2);
#define IEEE80211_FCTL_FTYPE 0x000c
#define IEEE80211_FCTL_STYPE 0x00f0
#define IEEE80211_FCTL_TODS 0x0100
#define IEEE80211_FCTL_FROMDS 0x0200
#define IEEE80211_FCTL_MOREFRAGS 0x0400
#define IEEE80211_FCTL_RETRY 0x0800
#define IEEE80211_FCTL_PM 0x1000
#define IEEE80211_FCTL_PROTECTED 0x4000
#define IEEE80211_FCTL_ORDER 0x8000
#define IEEE80211_SCTL_FRAG 0x000f
#define IEEE80211_SCTL_SEQ 0xfff0
#define IEEE80211_FTYPE_MGMT 0x0000
#define IEEE80211_FTYPE_CTL 0x0004
#define IEEE80211_FTYPE_DATA 0x0008
#define IEEE80211_STYPE_ASSOC_REQ 0x0000
#define IEEE80211_STYPE_PROBE_REQ 0x0040
#define IEEE80211_STYPE_PROBE_RESP 0x0050
#define IEEE80211_STYPE_BEACON 0x0080
#define IEEE80211_STYPE_ACTION 0x00d0
#define IEEE80211_STYPE_NULLFUNC 0x0040
#define IEEE80211_STYPE_QOS_DATA 0x0080
#define IEEE80211_STYPE_QOS_NULLFUNC 0x00c0
#define IEEE80211_STYPE_PSPOLL 0x00a0
#define IEEE80211_STYPE_TRIGGER 0x0020
#define __FC_IS(name, mask, want) static inline bool ieee80211_##name(__le16 fc) { return (fc & (mask)) == (want); }
__FC_IS(is_mgmt, 0x000c, 0x0000)
__FC_IS(is_ctl, 0x000c, 0x0004)
__FC_IS(is_data, 0x000c, 0x0008)
__FC_IS(is_data_qos, 0x008c, 0x0088)
__FC_IS(is_beacon, 0x00fc, 0x0080)
__FC_IS(is_probe_req, 0x00fc, 0x0040)
__FC_IS(is_probe_resp, 0x00fc, 0x0050)
__FC_IS(is_assoc_req, 0x00fc, 0x0000)
__FC_IS(is_nullfunc, 0x00fc, 0x0048)
__FC_IS(is_trigger, 0x00fc, 0x0024)
__FC_IS(has_tods, 0x0100, 0x0100)
__FC_IS(has_fromds, 0x0200, 0x0200)
__FC_IS(has_a4, 0x0300, 0x0300)
__FC_IS(has_protected, 0x4000, 0x4000)
__FC_IS(has_order, 0x8000, 0x8000)
static inline bool ieee80211_is_data_present(__le16 fc) { return (fc & 0x004c) == 0x0008; }
static inline unsigned ieee80211_hdrlen(__le16 fc)
{
	if (ieee80211_is_data(fc))
		return 24 + (ieee80211_has_a4(fc) ? 6 : 0) + (ieee80211_is_data_qos(fc) ? 2 + (ieee80211_has_order(fc) ? 4 : 0) : 0);
	if (ieee80211_is_mgmt(fc))
		return 24 + (ieee80211_has_order(fc) ? 4 : 0);
	return (fc & 0x00e0) == 0x00c0 ? 10 : 16;
}
static inline u8 *ieee80211_get_qos_ctl(struct ieee80211_hdr *h) { return (u8 *)h + (ieee80211_has_a4(h->frame_control) ? 30 : 24); }
#define IEEE80211_QOS_CTL_LEN 2
#define IEEE80211_QOS_CTL_TID_MASK 0x000f
#define IEEE80211_QOS_CTL_TAG1D_MASK 0x0007
#define IEEE80211_QOS_CTL_EOSP 0x0010
#define IEEE80211_QOS_CTL_A_MSDU_PRESENT 0x0080
#define IEEE80211_HT_CTL_LEN 4
#define IEEE80211_CCMP_HDR_LEN 8
#define IEEE80211_CCMP_MIC_LEN 8
#define IEEE80211_MAX_SSID_LEN 32
#define IEEE80211_MAX_DATA_LEN 2304
#define IEEE80211_NUM_ACS 4
#define IEEE80211_NUM_TIDS 16
#define IEEE80211_WMM_IE_STA_QOSINFO_SP_ALL 0
#define ieee80211_tu_to_usec(x) ((x) * 1024)
#define WLAN_EID_SSID 0
#define WLAN_EID_DS_PARAMS 3
#define WLAN_EID_HT_OPERATION 61
#define WLAN_EID_EXT_CAPABILITY 127
#define WLAN_EID_VENDOR_SPECIFIC 221
#define WLAN_EXT_CAPA10_OBSS_NARROW_BW_RU_TOLERANCE_SUPPORT BIT(7)
#define WLAN_OUI_WFA 0x506f9a
#define WLAN_OUI_TYPE_WFA_P2P 9
#define WLAN_CATEGORY_SA_QUERY 8
#define WLAN_ACTION_SA_QUERY_RESPONSE 1
#define WLAN_CIPHER_SUITE_WEP40 0x000fac01
#define WLAN_CIPHER_SUITE_TKIP 0x000fac02
#define WLAN_CIPHER_SUITE_CCMP 0x000fac04
#define WLAN_CIPHER_SUITE_WEP104 0x000fac05
#define WLAN_CIPHER_SUITE_AES_CMAC 0x000fac06
#define WLAN_CIPHER_SUITE_GCMP 0x000fac08
#define WLAN_CIPHER_SUITE_GCMP_256 0x000fac09
#define WLAN_CIPHER_SUITE_CCMP_256 0x000fac0a
#define WLAN_CIPHER_SUITE_BIP_GMAC_128 0x000fac0b
#define WLAN_CIPHER_SUITE_BIP_GMAC_256 0x000fac0c
#define WLAN_CIPHER_SUITE_BIP_CMAC_256 0x000fac0d
enum ieee80211_key_len { WLAN_KEY_LEN_WEP40 = 5, WLAN_KEY_LEN_WEP104 = 13, WLAN_KEY_LEN_CCMP = 16, WLAN_KEY_LEN_CCMP_256 = 32, WLAN_KEY_LEN_TKIP = 32, WLAN_KEY_LEN_AES_CMAC = 16, WLAN_KEY_LEN_GCMP = 16, WLAN_KEY_LEN_GCMP_256 = 32 };
struct element { u8 id, datalen, data[]; } __packed;
static inline const struct element *cfg80211_find_elem(u8 id, const u8 *p, int n)
{
	for (; n >= 2 && n >= 2 + p[1]; n -= 2 + p[1], p += 2 + p[1])
		if (p[0] == id)
			return (const struct element *)p;
	return NULL;
}
#define cfg80211_find_ie(i, p, n) ((const u8 *)cfg80211_find_elem(i, p, n))

/* ---- bands, channels, rates ---- */
enum nl80211_dfs_regions { NL80211_DFS_UNSET, NL80211_DFS_FCC, NL80211_DFS_ETSI, NL80211_DFS_JP };
enum nl80211_band { NL80211_BAND_2GHZ, NL80211_BAND_5GHZ, NL80211_BAND_60GHZ, NL80211_BAND_6GHZ, NUM_NL80211_BANDS };
static inline int cfg80211_get_ies_channel_number(const u8 *ies, size_t len, enum nl80211_band band)
{
	if (!ies || len > __INT_MAX__ || (band != NL80211_BAND_2GHZ && band != NL80211_BAND_5GHZ))
		return -1;
	const struct element *e = cfg80211_find_elem(WLAN_EID_DS_PARAMS, ies, len);
	if (e && e->datalen == 1)
		return e->data[0];
	/* HT Operation contains the primary channel, five parameter bytes and a 16-byte MCS set. */
	e = cfg80211_find_elem(WLAN_EID_HT_OPERATION, ies, len);
	return e && e->datalen >= 22 ? e->data[0] : -1;
}
enum nl80211_chan_width { NL80211_CHAN_WIDTH_20_NOHT, NL80211_CHAN_WIDTH_20, NL80211_CHAN_WIDTH_40, NL80211_CHAN_WIDTH_80, NL80211_CHAN_WIDTH_80P80, NL80211_CHAN_WIDTH_160, NL80211_CHAN_WIDTH_5, NL80211_CHAN_WIDTH_10, NL80211_CHAN_WIDTH_320 = 13 };
enum nl80211_channel_type { NL80211_CHAN_NO_HT, NL80211_CHAN_HT20 };
#define IEEE80211_CHAN_DISABLED BIT(0)
#define IEEE80211_CHAN_NO_IR BIT(1)
#define IEEE80211_CHAN_RADAR BIT(3)
#define IEEE80211_CHAN_NO_HT40PLUS BIT(4)
#define IEEE80211_CHAN_NO_HT40MINUS BIT(5)
#define IEEE80211_CHAN_NO_80MHZ BIT(7)
#define IEEE80211_CHAN_PSD BIT(27)
struct ieee80211_channel { enum nl80211_band band; u32 center_freq; u16 freq_offset, hw_value; u32 flags; int max_antenna_gain, max_power, max_reg_power; bool beacon_found; s8 psd; };
struct ieee80211_rate { u32 flags; u16 bitrate, hw_value, hw_value_short; };
#define IEEE80211_RATE_SHORT_PREAMBLE BIT(0)
struct cfg80211_chan_def { struct ieee80211_channel *chan; enum nl80211_chan_width width; u32 center_freq1, center_freq2; u16 freq1_offset, punctured; };
static inline void cfg80211_chandef_create(struct cfg80211_chan_def *d, struct ieee80211_channel *c, enum nl80211_channel_type t) { *d = (struct cfg80211_chan_def){ .chan = c, .width = t == NL80211_CHAN_NO_HT ? NL80211_CHAN_WIDTH_20_NOHT : NL80211_CHAN_WIDTH_20, .center_freq1 = c->center_freq }; }
static inline int ieee80211_channel_to_frequency(int c, enum nl80211_band b)
{
	if (b == NL80211_BAND_2GHZ) return c == 14 ? 2484 : 2407 + c * 5;
	if (b == NL80211_BAND_6GHZ) return c == 2 ? 5935 : 5950 + c * 5;
	return c >= 182 && c <= 196 ? 4000 + c * 5 : 5000 + c * 5;
}
static inline bool cfg80211_channel_is_psc(struct ieee80211_channel *c) { return c->band == NL80211_BAND_6GHZ && (c->hw_value & 15) == 5; }

/* HT, VHT, HE and EHT capability elements as transmitted */
struct ieee80211_mcs_info { u8 rx_mask[10]; __le16 rx_highest; u8 tx_params, reserved[3]; } __packed;
struct ieee80211_sta_ht_cap { u16 cap; bool ht_supported; u8 ampdu_factor, ampdu_density; struct ieee80211_mcs_info mcs; };
struct ieee80211_vht_mcs_info { __le16 rx_mcs_map, rx_highest, tx_mcs_map, tx_highest; } __packed;
struct ieee80211_sta_vht_cap { bool vht_supported; u32 cap; struct ieee80211_vht_mcs_info vht_mcs; };
struct ieee80211_he_cap_elem { u8 mac_cap_info[6], phy_cap_info[11]; } __packed;
struct ieee80211_he_mcs_nss_supp { __le16 rx_mcs_80, tx_mcs_80, rx_mcs_160, tx_mcs_160, rx_mcs_80p80, tx_mcs_80p80; } __packed;
#define IEEE80211_HE_PPE_THRES_MAX_LEN 25
struct ieee80211_sta_he_cap { bool has_he; struct ieee80211_he_cap_elem he_cap_elem; struct ieee80211_he_mcs_nss_supp he_mcs_nss_supp; u8 ppe_thres[25]; };
struct ieee80211_he_6ghz_capa { __le16 capa; } __packed;
struct ieee80211_eht_cap_elem_fixed { u8 mac_cap_info[2], phy_cap_info[9]; } __packed;
struct ieee80211_eht_mcs_nss_supp_20mhz_only { union { struct { u8 rx_tx_mcs7_max_nss, rx_tx_mcs9_max_nss, rx_tx_mcs11_max_nss, rx_tx_mcs13_max_nss; }; u8 rx_tx_max_nss[4]; }; } __packed;
struct ieee80211_eht_mcs_nss_supp_bw { union { struct { u8 rx_tx_mcs9_max_nss, rx_tx_mcs11_max_nss, rx_tx_mcs13_max_nss; }; u8 rx_tx_max_nss[3]; }; } __packed;
struct ieee80211_eht_mcs_nss_supp { union { struct ieee80211_eht_mcs_nss_supp_20mhz_only only_20mhz; struct { struct ieee80211_eht_mcs_nss_supp_bw _80, _160, _320; } __packed bw; }; } __packed;
struct ieee80211_sta_eht_cap { bool has_eht; struct ieee80211_eht_cap_elem_fixed eht_cap_elem; struct ieee80211_eht_mcs_nss_supp eht_mcs_nss_supp; u8 eht_ppe_thres[62]; };
struct ieee80211_sband_iftype_data { u16 types_mask; struct ieee80211_sta_he_cap he_cap; struct ieee80211_he_6ghz_capa he_6ghz_capa; struct ieee80211_sta_eht_cap eht_cap; struct { const u8 *data; unsigned len; } vendor_elems; };
struct ieee80211_supported_band { struct ieee80211_channel *channels; struct ieee80211_rate *bitrates; enum nl80211_band band; int n_channels, n_bitrates; struct ieee80211_sta_ht_cap ht_cap; struct ieee80211_sta_vht_cap vht_cap; u16 n_iftype_data; const struct ieee80211_sband_iftype_data *iftype_data; };
#define _ieee80211_set_sband_iftype_data(s, d, n) ((s)->iftype_data = (d), (s)->n_iftype_data = (n))
#define ieee80211_set_sband_iftype_data(s, d) _ieee80211_set_sband_iftype_data(s, d, ARRAY_SIZE(d))

#define IEEE80211_HT_CAP_LDPC_CODING 0x0001
#define IEEE80211_HT_CAP_SUP_WIDTH_20_40 0x0002
#define IEEE80211_HT_CAP_SM_PS 0x000c
#define IEEE80211_HT_CAP_SGI_20 0x0020
#define IEEE80211_HT_CAP_SGI_40 0x0040
#define IEEE80211_HT_CAP_TX_STBC 0x0080
#define IEEE80211_HT_CAP_RX_STBC 0x0300
#define IEEE80211_HT_CAP_RX_STBC_SHIFT 8
#define IEEE80211_HT_CAP_MAX_AMSDU 0x0800
#define IEEE80211_HT_CAP_DSSSCCK40 0x1000
#define IEEE80211_HT_MCS_TX_DEFINED 0x01
#define IEEE80211_HT_MAX_AMPDU_FACTOR 13
#define IEEE80211_HT_MAX_AMPDU_64K 3
#define IEEE80211_HT_MPDU_DENSITY_NONE 0
#define IEEE80211_HT_MPDU_DENSITY_2 4
#define IEEE80211_HT_MPDU_DENSITY_16 7
#define IEEE80211_VHT_MCS_SUPPORT_0_7 0
#define IEEE80211_VHT_MCS_SUPPORT_0_8 1
#define IEEE80211_VHT_MCS_SUPPORT_0_9 2
#define IEEE80211_VHT_MCS_NOT_SUPPORTED 3
#define IEEE80211_VHT_CAP_MAX_MPDU_LENGTH_11454 0x2
#define IEEE80211_VHT_CAP_SUPP_CHAN_WIDTH_160MHZ 0x4
#define IEEE80211_VHT_CAP_RXLDPC 0x10
#define IEEE80211_VHT_CAP_SHORT_GI_80 0x20
#define IEEE80211_VHT_CAP_SHORT_GI_160 0x40
#define IEEE80211_VHT_CAP_TXSTBC 0x80
#define IEEE80211_VHT_CAP_RXSTBC_1 0x100
#define IEEE80211_VHT_CAP_RXSTBC_MASK 0x700
#define IEEE80211_VHT_CAP_SU_BEAMFORMER_CAPABLE 0x800
#define IEEE80211_VHT_CAP_SU_BEAMFORMEE_CAPABLE 0x1000
#define IEEE80211_VHT_CAP_BEAMFORMEE_STS_SHIFT 13
#define IEEE80211_VHT_CAP_SOUNDING_DIMENSIONS_SHIFT 16
#define IEEE80211_VHT_CAP_SOUNDING_DIMENSIONS_MASK (7 << 16)
#define IEEE80211_VHT_CAP_MU_BEAMFORMER_CAPABLE 0x80000
#define IEEE80211_VHT_CAP_MU_BEAMFORMEE_CAPABLE 0x100000
#define IEEE80211_VHT_CAP_HTC_VHT 0x400000
#define IEEE80211_VHT_CAP_MAX_A_MPDU_LENGTH_EXPONENT_MASK (7 << 23)
#define IEEE80211_VHT_MAX_AMPDU_1024K 7
#define IEEE80211_VHT_EXT_NSS_BW_CAPABLE BIT(13)

/* HE MAC and PHY capability octets, IEEE 802.11ax 9.4.2.248 */
#define IEEE80211_HE_MAC_CAP0_HTC_HE 0x01
#define IEEE80211_HE_MAC_CAP1_TF_MAC_PAD_DUR_16US 0x08
#define IEEE80211_HE_MAC_CAP2_ALL_ACK 0x02
#define IEEE80211_HE_MAC_CAP2_BSR 0x08
#define IEEE80211_HE_MAC_CAP3_OMI_CONTROL 0x02
#define IEEE80211_HE_MAC_CAP3_MAX_AMPDU_LEN_EXP_EXT_2 0x10
#define IEEE80211_HE_MAC_CAP3_MAX_AMPDU_LEN_EXP_MASK 0x18
#define IEEE80211_HE_MAC_CAP4_OPS 0x20
#define IEEE80211_HE_MAC_CAP4_AMSDU_IN_AMPDU 0x40
#define IEEE80211_HE_MAC_CAP5_HT_VHT_TRIG_FRAME_RX 0x40
#define IEEE80211_HE_PHY_CAP0_CHANNEL_WIDTH_SET_40MHZ_IN_2G 0x02
#define IEEE80211_HE_PHY_CAP0_CHANNEL_WIDTH_SET_40MHZ_80MHZ_IN_5G 0x04
#define IEEE80211_HE_PHY_CAP0_CHANNEL_WIDTH_SET_160MHZ_IN_5G 0x08
#define IEEE80211_HE_PHY_CAP0_CHANNEL_WIDTH_SET_80PLUS80_MHZ_IN_5G 0x10
#define IEEE80211_HE_PHY_CAP0_CHANNEL_WIDTH_SET_MASK_ALL 0xfe
#define IEEE80211_HE_PHY_CAP1_DEVICE_CLASS_A 0x10
#define IEEE80211_HE_PHY_CAP1_LDPC_CODING_IN_PAYLOAD 0x20
#define IEEE80211_HE_PHY_CAP1_HE_LTF_AND_GI_FOR_HE_PPDUS_0_8US 0x40
#define IEEE80211_HE_PHY_CAP2_NDP_4x_LTF_AND_3_2US 0x02
#define IEEE80211_HE_PHY_CAP2_STBC_TX_UNDER_80MHZ 0x04
#define IEEE80211_HE_PHY_CAP2_STBC_RX_UNDER_80MHZ 0x08
#define IEEE80211_HE_PHY_CAP2_DOPPLER_TX 0x10
#define IEEE80211_HE_PHY_CAP3_DCM_MAX_CONST_TX_16_QAM 0x03
#define IEEE80211_HE_PHY_CAP3_DCM_MAX_TX_NSS_2 0x04
#define IEEE80211_HE_PHY_CAP3_DCM_MAX_CONST_RX_16_QAM 0x18
#define IEEE80211_HE_PHY_CAP3_RX_PARTIAL_BW_SU_IN_20MHZ_MU 0x40
#define IEEE80211_HE_PHY_CAP3_SU_BEAMFORMER 0x80
#define IEEE80211_HE_PHY_CAP4_SU_BEAMFORMEE 0x01
#define IEEE80211_HE_PHY_CAP4_MU_BEAMFORMER 0x02
#define IEEE80211_HE_PHY_CAP4_BEAMFORMEE_MAX_STS_UNDER_80MHZ_4 0x0c
#define IEEE80211_HE_PHY_CAP4_BEAMFORMEE_MAX_STS_ABOVE_80MHZ_4 0x60
#define IEEE80211_HE_PHY_CAP5_BEAMFORMEE_NUM_SND_DIM_UNDER_80MHZ_MASK 0x07
#define IEEE80211_HE_PHY_CAP5_NG16_SU_FEEDBACK 0x40
#define IEEE80211_HE_PHY_CAP5_NG16_MU_FEEDBACK 0x80
#define IEEE80211_HE_PHY_CAP6_CODEBOOK_SIZE_42_SU 0x01
#define IEEE80211_HE_PHY_CAP6_CODEBOOK_SIZE_75_MU 0x02
#define IEEE80211_HE_PHY_CAP6_TRIG_SU_BEAMFORMING_FB 0x04
#define IEEE80211_HE_PHY_CAP6_TRIG_CQI_FB 0x10
#define IEEE80211_HE_PHY_CAP6_PARTIAL_BW_EXT_RANGE 0x20
#define IEEE80211_HE_PHY_CAP6_PPE_THRESHOLD_PRESENT 0x80
#define IEEE80211_HE_PHY_CAP7_POWER_BOOST_FACTOR_SUPP 0x02
#define IEEE80211_HE_PHY_CAP7_HE_SU_MU_PPDU_4XLTF_AND_08_US_GI 0x04
#define IEEE80211_HE_PHY_CAP7_MAX_NC_1 0x08
#define IEEE80211_HE_PHY_CAP8_HE_ER_SU_PPDU_4XLTF_AND_08_US_GI 0x01
#define IEEE80211_HE_PHY_CAP8_20MHZ_IN_160MHZ_HE_PPDU 0x04
#define IEEE80211_HE_PHY_CAP8_80MHZ_IN_160MHZ_HE_PPDU 0x08
#define IEEE80211_HE_PHY_CAP8_HE_ER_SU_1XLTF_AND_08_US_GI 0x10
#define IEEE80211_HE_PHY_CAP8_DCM_MAX_RU_996 0x80
#define IEEE80211_HE_PHY_CAP9_LONGER_THAN_16_SIGB_OFDM_SYM 0x01
#define IEEE80211_HE_PHY_CAP9_TX_1024_QAM_LESS_THAN_242_TONE_RU 0x04
#define IEEE80211_HE_PHY_CAP9_RX_1024_QAM_LESS_THAN_242_TONE_RU 0x08
#define IEEE80211_HE_PHY_CAP9_RX_FULL_BW_SU_USING_MU_WITH_COMP_SIGB 0x10
#define IEEE80211_HE_PHY_CAP9_RX_FULL_BW_SU_USING_MU_WITH_NON_COMP_SIGB 0x20
#define IEEE80211_HE_PHY_CAP9_NOMINAL_PKT_PADDING_0US 0
#define IEEE80211_HE_PHY_CAP9_NOMINAL_PKT_PADDING_8US 1
#define IEEE80211_HE_PHY_CAP9_NOMINAL_PKT_PADDING_16US 2
#define IEEE80211_HE_PHY_CAP9_NOMINAL_PKT_PADDING_MASK 0xc0
#define IEEE80211_HE_MCS_SUPPORT_0_7 0
#define IEEE80211_HE_MCS_SUPPORT_0_9 1
#define IEEE80211_HE_MCS_SUPPORT_0_11 2
#define IEEE80211_HE_MCS_NOT_SUPPORTED 3
#define IEEE80211_HE_6GHZ_CAP_MIN_MPDU_START 0x0007
#define IEEE80211_HE_6GHZ_CAP_MAX_AMPDU_LEN_EXP 0x0038
#define IEEE80211_HE_6GHZ_CAP_MAX_MPDU_LEN 0x00c0
#define IEEE80211_HE_OPERATION_ER_SU_DISABLE 0x00010000
#define IEEE80211_PPE_THRES_NSS_MASK 0x07
#define IEEE80211_PPE_THRES_RU_INDEX_BITMASK_MASK 0x78
#define IEEE80211_PPE_THRES_INFO_PPET_SIZE 3
#define IEEE80211_PPE_THRES_INFO_HEADER_SIZE 7

/* EHT capability octets, IEEE 802.11be 9.4.2.323 */
#define IEEE80211_EHT_MAC_CAP0_MAX_MPDU_LEN_MASK 0xc0
#define IEEE80211_EHT_MAC_CAP0_MAX_MPDU_LEN_7991 1
#define IEEE80211_EHT_PHY_CAP0_320MHZ_IN_6GHZ 0x02
#define IEEE80211_EHT_PHY_CAP0_NDP_4_EHT_LFT_32_GI 0x08
#define IEEE80211_EHT_PHY_CAP0_SU_BEAMFORMEE 0x40
#define IEEE80211_EHT_PHY_CAP0_BEAMFORMEE_SS_80MHZ_MASK 0x80
#define IEEE80211_EHT_PHY_CAP1_BEAMFORMEE_SS_80MHZ_MASK 0x03
#define IEEE80211_EHT_PHY_CAP1_BEAMFORMEE_SS_160MHZ_MASK 0x1c
#define IEEE80211_EHT_PHY_CAP1_BEAMFORMEE_SS_320MHZ_MASK 0xe0
#define IEEE80211_EHT_PHY_CAP3_CODEBOOK_4_2_SU_FDBK 0x04
#define IEEE80211_EHT_PHY_CAP3_CODEBOOK_7_5_MU_FDBK 0x08
#define IEEE80211_EHT_PHY_CAP3_TRIG_SU_BF_FDBK 0x10
#define IEEE80211_EHT_PHY_CAP3_TRIG_MU_BF_PART_BW_FDBK 0x20
#define IEEE80211_EHT_PHY_CAP3_TRIG_CQI_FDBK 0x40
#define IEEE80211_EHT_PHY_CAP4_POWER_BOOST_FACT_SUPP 0x04
#define IEEE80211_EHT_PHY_CAP4_MAX_NC_MASK 0xf0
#define IEEE80211_EHT_PHY_CAP5_PPE_THRESHOLD_PRESENT 0x08
#define IEEE80211_EHT_PHY_CAP5_COMMON_NOMINAL_PKT_PAD_MASK 0x30
#define IEEE80211_EHT_PHY_CAP5_COMMON_NOMINAL_PKT_PAD_0US 0
#define IEEE80211_EHT_PHY_CAP5_COMMON_NOMINAL_PKT_PAD_8US 1
#define IEEE80211_EHT_PHY_CAP5_COMMON_NOMINAL_PKT_PAD_16US 2
#define IEEE80211_EHT_PHY_CAP5_COMMON_NOMINAL_PKT_PAD_20US 3
#define IEEE80211_EHT_PHY_CAP6_MCS15_SUPP_MASK 0x78
#define IEEE80211_EHT_MCS_NSS_RX 0x0f
#define IEEE80211_EHT_MCS_NSS_TX 0xf0
#define IEEE80211_EHT_PPE_THRES_INFO_HEADER_SIZE 9
#define IEEE80211_EHT_PPE_THRES_INFO_PPET_SIZE 3
#define IEEE80211_EHT_PPE_THRES_RU_INDEX_BITMASK_MASK 0x1f0
#define IEEE80211_EHT_PPE_THRES_NSS_MASK 0x0f

/* ---- rates ---- */
struct rate_info { u16 flags, legacy; u8 mcs, nss, bw, he_gi, he_dcm, he_ru_alloc, eht_gi, eht_ru_alloc; };
enum { RATE_INFO_FLAGS_MCS = BIT(0), RATE_INFO_FLAGS_VHT_MCS = BIT(1), RATE_INFO_FLAGS_SHORT_GI = BIT(2), RATE_INFO_FLAGS_HE_MCS = BIT(4), RATE_INFO_FLAGS_EHT_MCS = BIT(7) };
enum { RATE_INFO_BW_20, RATE_INFO_BW_5, RATE_INFO_BW_10, RATE_INFO_BW_40, RATE_INFO_BW_80, RATE_INFO_BW_160, RATE_INFO_BW_HE_RU, RATE_INFO_BW_320, RATE_INFO_BW_EHT_RU };
enum { NL80211_RATE_INFO_HE_GI_0_8, NL80211_RATE_INFO_HE_GI_1_6, NL80211_RATE_INFO_HE_GI_3_2 };
enum { NL80211_RATE_INFO_EHT_GI_0_8, NL80211_RATE_INFO_EHT_GI_1_6, NL80211_RATE_INFO_EHT_GI_3_2 };
enum nl80211_he_ru_alloc { NL80211_RATE_INFO_HE_RU_ALLOC_26, NL80211_RATE_INFO_HE_RU_ALLOC_52, NL80211_RATE_INFO_HE_RU_ALLOC_106, NL80211_RATE_INFO_HE_RU_ALLOC_242, NL80211_RATE_INFO_HE_RU_ALLOC_484, NL80211_RATE_INFO_HE_RU_ALLOC_996, NL80211_RATE_INFO_HE_RU_ALLOC_2x996 };
u32 lx_bitrate(struct rate_info *); /* 100 kbit/s */
#define cfg80211_calculate_bitrate(r) lx_bitrate(r)
struct cfg80211_bitrate_mask { struct { u32 legacy; u8 ht_mcs[10]; u16 vht_mcs[8], he_mcs[8]; int gi, he_gi, he_ltf; } control[NUM_NL80211_BANDS]; };

/* ---- receive ---- */
enum { RX_ENC_LEGACY, RX_ENC_HT, RX_ENC_VHT, RX_ENC_HE, RX_ENC_EHT };
#define RX_FLAG_DECRYPTED BIT(1)
#define RX_FLAG_FAILED_FCS_CRC BIT(5)
#define RX_FLAG_MACTIME_START BIT(7)
#define RX_FLAG_NO_SIGNAL_VAL BIT(8)
#define RX_FLAG_RADIOTAP_HE BIT(26)
#define RX_FLAG_RADIOTAP_TLV_AT_END BIT(27)
#define RX_ENC_FLAG_SHORT_GI BIT(2)
#define RX_ENC_FLAG_LDPC BIT(6)
#define RX_ENC_FLAG_STBC_MASK 0x30
#define RX_ENC_FLAG_STBC_SHIFT 4
struct ieee80211_rx_status {
	u64 mactime, boottime_ns; u32 device_timestamp, flag; u16 freq; u8 enc_flags, encoding, bw;
	union { struct { u8 he_ru:3, he_gi:2, he_dcm:1; }; struct { u8 ru:4, gi:2; } eht; };
	u8 rate_idx, nss, rx_flags, band, antenna; s8 signal; u8 chains; s8 chain_signal[4]; bool link_valid; u8 link_id;
};
_Static_assert(sizeof(struct ieee80211_rx_status) <= 80, "rx status");
#define IEEE80211_SKB_RXCB(s) ((struct ieee80211_rx_status *)(s)->cb)

/* ---- interfaces and peers ---- */
enum nl80211_iftype { NL80211_IFTYPE_UNSPECIFIED, NL80211_IFTYPE_ADHOC, NL80211_IFTYPE_STATION, NL80211_IFTYPE_AP, NL80211_IFTYPE_AP_VLAN, NL80211_IFTYPE_WDS, NL80211_IFTYPE_MONITOR, NL80211_IFTYPE_MESH_POINT, NL80211_IFTYPE_P2P_CLIENT, NL80211_IFTYPE_P2P_GO, NL80211_IFTYPE_P2P_DEVICE, NUM_NL80211_IFTYPES };
#define IEEE80211_MLD_MAX_NUM_LINKS 15
#define IEEE80211_INVAL_HW_QUEUE 0xff
#define for_each_valid_link(ptr, i) for ((i) = 0; (i) < 1; (i)++)
enum ieee80211_ac_numbers { IEEE80211_AC_VO, IEEE80211_AC_VI, IEEE80211_AC_BE, IEEE80211_AC_BK };
struct ieee80211_he_mu_edca_param_ac_rec { u8 aifsn, ecw_min_max, mu_edca_timer; } __packed;
struct ieee80211_tx_queue_params { u16 txop, cw_min, cw_max; u8 aifs; bool acm, uapsd, mu_edca; struct ieee80211_he_mu_edca_param_ac_rec mu_edca_param_rec; };
struct ieee80211_p2p_noa_desc { u8 count; __le32 duration, interval, start_time; } __packed;
struct ieee80211_p2p_noa_attr { u8 index, oppps_ctwindow; struct ieee80211_p2p_noa_desc desc[4]; } __packed;
#define IEEE80211_P2P_NOA_DESC_MAX 4
#define IEEE80211_P2P_ATTR_ABSENCE_NOTICE 12
#define IEEE80211_P2P_OPPPS_ENABLE_BIT BIT(7)
#define IEEE80211_P2P_OPPPS_CTWINDOW_MASK 0x7f
enum ieee80211_ap_reg_power { IEEE80211_REG_UNSET_AP, IEEE80211_REG_LPI_AP, IEEE80211_REG_SP_AP, IEEE80211_REG_VLP_AP };
enum { IEEE80211_TPE_CAT_6GHZ_DEFAULT, IEEE80211_TPE_CAT_6GHZ_SUBORDINATE, IEEE80211_TPE_CAT_6GHZ_NUM };
#define IEEE80211_TPE_EIRP_ENTRIES_320MHZ 5
#define IEEE80211_TPE_PSD_ENTRIES_320MHZ 16
struct ieee80211_parsed_tpe_eirp { bool valid; s8 power[5]; u8 count; };
struct ieee80211_parsed_tpe_psd { bool valid; s8 power[16]; u8 count, n; };
struct ieee80211_parsed_tpe { struct ieee80211_parsed_tpe_eirp max_local[2], max_reg_client[2]; struct ieee80211_parsed_tpe_psd psd_local[2], psd_reg_client[2]; };
struct ieee80211_chan_req { struct cfg80211_chan_def oper; };
struct ieee80211_chanctx_conf { struct cfg80211_chan_def def, min_def; u8 rx_chains_static, rx_chains_dynamic; bool radar_enabled; int radio_idx; u8 drv_priv[64] __aligned(8); };
struct cfg80211_he_bss_color { u8 color; bool enabled, partial; };
struct ieee80211_he_obss_pd { bool enable; u8 sr_ctrl, non_srg_max_offset, min_offset, max_offset, bss_color_bitmap[8], partial_bssid_bitmap[8]; };
struct ieee80211_bss_conf {
	struct ieee80211_vif *vif; const u8 *bssid; unsigned link_id; u8 addr[6];
	u8 htc_trig_based_pkt_ext; bool uora_exists; u16 frame_time_rts_th; bool he_support, eht_support, twt_requester, twt_responder;
	bool use_cts_prot, use_short_preamble, use_short_slot, enable_beacon; u8 dtim_period; u16 beacon_int, assoc_capability; u64 sync_tsf; u32 sync_device_ts; u8 sync_dtim_count;
	u32 basic_rates; struct ieee80211_rate *beacon_rate; int mcast_rate[NUM_NL80211_BANDS]; u16 ht_operation_mode; s32 cqm_rssi_thold; u32 cqm_rssi_hyst; s32 cqm_rssi_low, cqm_rssi_high;
	struct ieee80211_chan_req chanreq; bool qos, hidden_ssid; int txpower; struct ieee80211_p2p_noa_attr p2p_noa_attr; struct { u8 membership[8], position[16]; } mu_group; bool nontransmitted; u8 transmitter_bssid[6], bssid_index, bssid_indicator; bool ema_ap;
	struct { u32 params; u16 nss_set; } he_oper; struct ieee80211_he_obss_pd he_obss_pd; struct cfg80211_he_bss_color he_bss_color;
	struct ieee80211_chanctx_conf *chanctx_conf; enum ieee80211_ap_reg_power power_type; struct ieee80211_parsed_tpe tpe; u8 pwr_reduction; bool csa_active;
	bool vht_su_beamformer, vht_su_beamformee, vht_mu_beamformer, vht_mu_beamformee, he_su_beamformer, he_su_beamformee, he_mu_beamformer;
};
struct ieee80211_vif_cfg { bool assoc, ibss_joined, ibss_creator, ps, idle; u16 aid, eml_cap; __be32 arp_addr_list[4]; int arp_addr_cnt; u8 ssid[32]; size_t ssid_len; bool s1g; u8 ap_addr[6]; };
struct ieee80211_vif { enum nl80211_iftype type; struct ieee80211_vif_cfg cfg; struct ieee80211_bss_conf bss_conf; struct ieee80211_bss_conf *link_conf[15]; u16 valid_links, active_links, dormant_links; u8 addr[6] __aligned(2); bool p2p; u8 cab_queue, hw_queue[4]; struct ieee80211_txq *txq; u32 driver_flags; bool probe_req_reg, rx_mcast_action_reg; struct ieee80211_vif *mbssid_tx_vif; u8 drv_priv[] __aligned(16); };
#define ieee80211_vif_type_p2p(v) ((v)->type)
#define ieee80211_vif_is_mld(v) ((v)->valid_links != 0)
#define IEEE80211_VIF_BEACON_FILTER BIT(0)
#define IEEE80211_VIF_SUPPORTS_CQM_RSSI BIT(1)
enum ieee80211_sta_state { IEEE80211_STA_NOTEXIST, IEEE80211_STA_NONE, IEEE80211_STA_AUTH, IEEE80211_STA_ASSOC, IEEE80211_STA_AUTHORIZED };
enum ieee80211_sta_rx_bandwidth { IEEE80211_STA_RX_BW_20, IEEE80211_STA_RX_BW_40, IEEE80211_STA_RX_BW_80, IEEE80211_STA_RX_BW_160, IEEE80211_STA_RX_BW_320 };
enum ieee80211_smps_mode { IEEE80211_SMPS_AUTOMATIC, IEEE80211_SMPS_OFF, IEEE80211_SMPS_STATIC, IEEE80211_SMPS_DYNAMIC };
struct ieee80211_sta_agg { u16 max_amsdu_len, max_rc_amsdu_len, max_tid_amsdu_len[16]; };
struct ieee80211_link_sta { struct ieee80211_sta *sta; u8 addr[6]; u8 link_id; enum ieee80211_smps_mode smps_mode; u32 supp_rates[NUM_NL80211_BANDS]; struct ieee80211_sta_ht_cap ht_cap; struct ieee80211_sta_vht_cap vht_cap; struct ieee80211_sta_he_cap he_cap; struct ieee80211_he_6ghz_capa he_6ghz_capa; struct ieee80211_sta_eht_cap eht_cap; struct ieee80211_sta_agg agg; u8 rx_nss; enum ieee80211_sta_rx_bandwidth bandwidth; struct { bool txpwr; int type; s16 power; } txpwr; };
struct ieee80211_sta { u8 addr[6] __aligned(2); u16 aid, max_rx_aggregation_subframes; bool wme; u8 uapsd_queues, max_sp; struct ieee80211_txq *txq[17]; bool tdls, mfp, mlo; u8 max_amsdu_subframes; struct ieee80211_sta_agg *cur; u16 valid_links; struct ieee80211_link_sta deflink; struct ieee80211_link_sta *link[15]; u8 drv_priv[] __aligned(16); };
#define rate_supported(s, b, i) ((s)->deflink.supp_rates[b] >> (i) & 1)
struct ieee80211_txq { struct ieee80211_vif *vif; struct ieee80211_sta *sta; u8 tid, ac; struct sk_buff_head queue; bool may_burst; u8 drv_priv[] __aligned(16); };

/* ---- keys ---- */
enum set_key_cmd { SET_KEY, DISABLE_KEY };
#define IEEE80211_KEY_FLAG_GENERATE_IV BIT(1)
#define IEEE80211_KEY_FLAG_GENERATE_MMIC BIT(2)
#define IEEE80211_KEY_FLAG_PAIRWISE BIT(3)
#define IEEE80211_KEY_FLAG_SW_MGMT_TX BIT(4)
struct ieee80211_key_conf { atomic64_t tx_pn; u32 cipher; u8 icv_len, iv_len, hw_key_idx; s8 keyidx; u16 flags; s8 link_id; u8 keylen; u8 key[]; };

/* ---- transmit ---- */
#define IEEE80211_TX_CTL_REQ_TX_STATUS BIT(0)
#define IEEE80211_TX_CTL_ASSIGN_SEQ BIT(1)
#define IEEE80211_TX_CTL_NO_ACK BIT(2)
#define IEEE80211_TX_CTL_AMPDU BIT(6)
#define IEEE80211_TX_STAT_ACK BIT(9)
#define IEEE80211_TX_CTL_SEND_AFTER_DTIM BIT(4)
#define IEEE80211_TX_CTL_NO_CCK_RATE BIT(20)
#define IEEE80211_TX_CTL_TX_OFFCHAN BIT(13)
#define IEEE80211_TX_STAT_NOACK_TRANSMITTED BIT(28)
#define IEEE80211_TX_CTRL_PORT_CTRL_PROTO BIT(0)
struct ieee80211_tx_rate { s8 idx; u16 count, flags; };
struct ieee80211_tx_info { u32 flags; u8 band; u8 hw_queue; union { struct { u32 flags; struct ieee80211_vif *vif; struct ieee80211_key_conf *hw_key; bool use_rts; } control; struct { struct ieee80211_tx_rate rates[4]; s32 ack_signal; void *status_driver_data[3]; } status; u8 raw[48]; }; void *driver_data[2]; };
_Static_assert(sizeof(struct ieee80211_tx_info) <= 80, "tx info");
#define IEEE80211_SKB_CB(s) ((struct ieee80211_tx_info *)(s)->cb)
static inline void ieee80211_tx_info_clear_status(struct ieee80211_tx_info *i) { memset(i->raw, 0, sizeof(i->raw)); }
struct ieee80211_tx_control { struct ieee80211_sta *sta; };

/* ---- scanning, remain on channel, regulatory ---- */
#define NL80211_SCAN_FLAG_RANDOM_ADDR BIT(3)
#define NL80211_SCAN_FLAG_RANDOM_SN BIT(12)
struct cfg80211_ssid { u8 ssid[32], ssid_len; };
static inline bool cfg80211_ssid_eq(const struct cfg80211_ssid *a, const struct cfg80211_ssid *b)
{
	return a && b && a->ssid_len == b->ssid_len && a->ssid_len <= sizeof(a->ssid) &&
		!memcmp(a->ssid, b->ssid, a->ssid_len);
}
struct cfg80211_match_set { struct cfg80211_ssid ssid; u8 bssid[6]; s32 rssi_thold; };
struct cfg80211_scan_6ghz_params { u32 short_ssid; u32 channel_idx; u8 bssid[6]; bool unsolicited_probe, short_ssid_valid, psc_no_listen; s8 psd_20; };
struct cfg80211_scan_request { struct cfg80211_ssid *ssids; int n_ssids; u32 n_channels; const u8 *ie; size_t ie_len; u16 duration; bool duration_mandatory; u32 flags; u8 mac_addr[6], mac_addr_mask[6], bssid[6]; bool no_cck, scan_6ghz; u32 n_6ghz_params; struct cfg80211_scan_6ghz_params *scan_6ghz_params; struct ieee80211_channel *channels[]; };
struct cfg80211_sched_scan_plan { u32 interval, iterations; };
struct cfg80211_sched_scan_request { struct cfg80211_ssid *ssids; int n_ssids; u32 n_channels; struct cfg80211_match_set *match_sets; int n_match_sets; u32 delay; struct cfg80211_sched_scan_plan *scan_plans; int n_scan_plans; u8 mac_addr[6], mac_addr_mask[6]; u32 flags; struct ieee80211_channel *channels[]; };
struct ieee80211_scan_ies { const u8 *ies[NUM_NL80211_BANDS]; size_t len[NUM_NL80211_BANDS]; const u8 *common_ies; size_t common_ie_len; };
struct ieee80211_scan_request { struct ieee80211_scan_ies ies; struct cfg80211_scan_request req; };
struct cfg80211_scan_info { u64 scan_start_tsf; u8 tsf_bssid[6]; bool aborted; };
enum ieee80211_roc_type { IEEE80211_ROC_TYPE_NORMAL, IEEE80211_ROC_TYPE_MGMT_TX };
enum nl80211_reg_initiator { NL80211_REGDOM_SET_BY_CORE, NL80211_REGDOM_SET_BY_USER, NL80211_REGDOM_SET_BY_DRIVER, NL80211_REGDOM_SET_BY_COUNTRY_IE };
struct regulatory_request { enum nl80211_reg_initiator initiator; char alpha2[3]; int dfs_region, country_ie_env; };
#define REGULATORY_STRICT_REG BIT(1)
#define REGULATORY_COUNTRY_IE_IGNORE BIT(3)
#define REGULATORY_WIPHY_SELF_MANAGED BIT(7)

/* ---- driver registration ---- */
struct cfg80211_sar_freq_ranges { u32 start_freq, end_freq; };
struct cfg80211_sar_capa { int type; u32 num_freq_ranges; const struct cfg80211_sar_freq_ranges *freq_ranges; };
struct cfg80211_sar_sub_specs { s32 power; u32 freq_range_index; };
struct cfg80211_sar_specs { int type; u32 num_sub_specs; struct cfg80211_sar_sub_specs sub_specs[]; };
#define NL80211_SAR_TYPE_POWER 0
struct ieee80211_iface_limit { u16 max, types; };
struct ieee80211_iface_combination { const struct ieee80211_iface_limit *limits; u32 num_different_channels; u16 max_interfaces; u8 n_limits; };
struct wiphy_wowlan_support { u32 flags; int n_patterns, pattern_max_len, pattern_min_len, max_pkt_offset, max_nd_match_sets; };
struct cfg80211_wowlan { bool any, disconnect, magic_pkt; struct cfg80211_sched_scan_request *nd_config; };
struct cfg80211_bss_ies { u64 tsf; int len; u8 data[]; };
struct cfg80211_bss { struct ieee80211_channel *channel; const struct cfg80211_bss_ies *ies; };
enum { WIPHY_FLAG_SUPPORTS_TDLS = BIT(0), WIPHY_FLAG_TDLS_EXTERNAL_SETUP = BIT(1), WIPHY_FLAG_AP_UAPSD = BIT(2), WIPHY_FLAG_SPLIT_SCAN_6GHZ = BIT(3), WIPHY_FLAG_DISABLE_WEXT = BIT(4), WIPHY_FLAG_SUPPORTS_MLO = BIT(5), WIPHY_FLAG_SUPPORTS_EXT_KEK_KCK = BIT(6), WIPHY_FLAG_HAS_REMAIN_ON_CHANNEL = BIT(7) };
#define NL80211_FEATURE_SCAN_RANDOM_MAC_ADDR BIT(0)
enum { NL80211_EXT_FEATURE_CAN_REPLACE_PTK0, NL80211_EXT_FEATURE_SCAN_RANDOM_SN, NL80211_EXT_FEATURE_SET_SCAN_DWELL, NL80211_EXT_FEATURE_CQM_RSSI_LIST, NL80211_EXT_FEATURE_BEACON_RATE_LEGACY };
#define WIPHY_WOWLAN_MAGIC_PKT BIT(1)
#define WIPHY_WOWLAN_DISCONNECT BIT(2)
#define WIPHY_WOWLAN_NET_DETECT BIT(3)
struct ieee80211_regdomain { u32 n_reg_rules; char alpha2[3]; int dfs_region; };
struct wiphy { u8 perm_addr[6]; u16 interface_modes; u32 flags, features, regulatory_flags, available_antennas_tx, available_antennas_rx; unsigned long ext_features; u8 max_scan_ssids, max_sched_scan_reqs; int max_scan_ie_len, max_sched_scan_ie_len; u16 max_remain_on_channel_duration; int max_match_sets; const struct ieee80211_iface_combination *iface_combinations; int n_iface_combinations; const struct cfg80211_sar_capa *sar_capa; struct ieee80211_supported_band *bands[NUM_NL80211_BANDS]; void (*reg_notifier)(struct wiphy *, struct regulatory_request *); const struct wiphy_wowlan_support *wowlan; struct cfg80211_wowlan *wowlan_config; struct { u32 peer, vif; } tid_config_support; char fw_version[32]; u32 hw_version, rts_threshold; const struct ieee80211_regdomain *regd; struct mutex mtx; struct device dev; const u8 (*iftype_akm_suites); };
#define wiphy_ext_feature_set(w, f) ((w)->ext_features |= BIT(f))
#define wiphy_lock(w) ((void)(w))
#define wiphy_unlock(w) ((void)(w))
#define wiphy_dereference(w, p) (p)
#define wiphy_name(w) "wlan"
#define NL80211_TID_CONFIG_ATTR_AMPDU_CTRL 3
#define NL80211_TID_CONFIG_ATTR_AMSDU_CTRL 5
enum nl80211_tid_config { NL80211_TID_CONFIG_ENABLE, NL80211_TID_CONFIG_DISABLE };
struct cfg80211_tid_cfg { bool config_override; u8 tids; u64 mask; enum nl80211_tid_config noack, ampdu, rtscts, amsdu; };
struct cfg80211_tid_config { const u8 *peer; u32 n_tid_conf; struct cfg80211_tid_cfg tid_conf[]; };
enum { IEEE80211_CONF_MONITOR = BIT(0), IEEE80211_CONF_PS = BIT(1), IEEE80211_CONF_IDLE = BIT(2), IEEE80211_CONF_OFFCHANNEL = BIT(3) };
enum { IEEE80211_CONF_CHANGE_SMPS = BIT(1), IEEE80211_CONF_CHANGE_PS = BIT(4), IEEE80211_CONF_CHANGE_POWER = BIT(5), IEEE80211_CONF_CHANGE_CHANNEL = BIT(6), IEEE80211_CONF_CHANGE_IDLE = BIT(8), IEEE80211_CONF_CHANGE_MONITOR = BIT(3) };
struct ieee80211_conf { u32 flags; int power_level; struct cfg80211_chan_def chandef; };
struct ieee80211_hw { struct ieee80211_conf conf; struct wiphy *wiphy; void *priv; unsigned long flags[2]; unsigned extra_tx_headroom; int sta_data_size, vif_data_size, chanctx_data_size, txq_data_size; u16 queues, max_listen_interval, max_rx_aggregation_subframes, max_tx_aggregation_subframes, max_tx_fragments; u8 max_rates, max_report_rates; int max_rate_tries; u8 uapsd_queues, uapsd_max_sp_len, offchannel_tx_hw_queue; struct { u16 radiotap_mcs_details, radiotap_vht_details; }; u32 netdev_features; u16 max_mtu; struct { int units_pos; s16 accuracy; } radiotap_timestamp; };
#define SET_IEEE80211_DEV(h, d) ((h)->wiphy->dev.driver_data = (d))
#define SET_IEEE80211_PERM_ADDR(h, a) memcpy((h)->wiphy->perm_addr, a, 6)
#define wiphy_to_ieee80211_hw(w) lx_wiphy_hw(w)
struct ieee80211_hw *lx_wiphy_hw(struct wiphy *);
enum ieee80211_hw_flags { __HW_SIGNAL_DBM, __HW_HAS_RATE_CONTROL, __HW_MFP_CAPABLE, __HW_REPORTS_TX_ACK_STATUS, __HW_AMPDU_AGGREGATION, __HW_RX_INCLUDES_FCS, __HW_TX_AMSDU, __HW_SUPPORT_FAST_XMIT, __HW_SUPPORTS_AMSDU_IN_AMPDU, __HW_SUPPORTS_PS, __HW_SUPPORTS_DYNAMIC_PS, __HW_SINGLE_SCAN_ON_ALL_BANDS, __HW_SUPPORTS_MULTI_BSSID, __HW_WANT_MONITOR_VIF, __HW_CONNECTION_MONITOR, __HW_AP_LINK_PS, __HW_HAS_TX_QUEUE, __HW_SUPPORTS_VHT_EXT_NSS_BW, __HW_SUPPORTS_RC_TABLE, __HW_FLAG_COUNT };
#define ieee80211_hw_set(h, f) lx_hw_flag_set(h, #f)
#define ieee80211_hw_check(h, f) lx_hw_flag_check(h, #f)
void lx_hw_flag_set(struct ieee80211_hw *, const char *);
bool lx_hw_flag_check(struct ieee80211_hw *, const char *);

enum ieee80211_reconfig_type { IEEE80211_RECONFIG_TYPE_RESTART, IEEE80211_RECONFIG_TYPE_SUSPEND };
enum ieee80211_ampdu_mlme_action { IEEE80211_AMPDU_RX_START, IEEE80211_AMPDU_RX_STOP, IEEE80211_AMPDU_TX_START, IEEE80211_AMPDU_TX_STOP_CONT, IEEE80211_AMPDU_TX_STOP_FLUSH, IEEE80211_AMPDU_TX_STOP_FLUSH_CONT, IEEE80211_AMPDU_TX_OPERATIONAL };
#define IEEE80211_AMPDU_TX_START_IMMEDIATE 1
struct ieee80211_ampdu_params { enum ieee80211_ampdu_mlme_action action; struct ieee80211_sta *sta; u16 tid, ssn, buf_size; bool amsdu; u16 timeout; };
struct station_info { u64 filled; struct rate_info txrate, rxrate; s8 signal, signal_avg; };
#define NL80211_STA_INFO_TX_BITRATE 8
struct ieee80211_vif_chanctx_switch { struct ieee80211_vif *vif; struct ieee80211_bss_conf *link_conf; struct ieee80211_chanctx_conf *old_ctx, *new_ctx; };
enum ieee80211_chanctx_switch_mode { CHANCTX_SWMODE_REASSIGN_VIF, CHANCTX_SWMODE_SWAP_CONTEXTS };
struct ieee80211_prep_tx_info { u16 duration, subtype; bool success; int link_id; };
#define IEEE80211_CHANCTX_CHANGE_WIDTH BIT(0)
#define IEEE80211_RC_BW_CHANGED BIT(0)
#define IEEE80211_RC_SMPS_CHANGED BIT(1)
#define IEEE80211_RC_SUPP_RATES_CHANGED BIT(2)
#define IEEE80211_RC_NSS_CHANGED BIT(3)
enum { FIF_ALLMULTI = BIT(1), FIF_FCSFAIL = BIT(2), FIF_PLCPFAIL = BIT(3), FIF_BCN_PRBRESP_PROMISC = BIT(4), FIF_CONTROL = BIT(5), FIF_OTHER_BSS = BIT(6), FIF_PSPOLL = BIT(7), FIF_PROBE_REQ = BIT(8), FIF_MCAST_ACTION = BIT(9) };
enum { BSS_CHANGED_ASSOC = BIT(0), BSS_CHANGED_ERP_CTS_PROT = BIT(1), BSS_CHANGED_ERP_PREAMBLE = BIT(2), BSS_CHANGED_ERP_SLOT = BIT(3), BSS_CHANGED_HT = BIT(4), BSS_CHANGED_BASIC_RATES = BIT(5), BSS_CHANGED_BEACON_INT = BIT(6), BSS_CHANGED_BSSID = BIT(7), BSS_CHANGED_BEACON = BIT(8), BSS_CHANGED_BEACON_ENABLED = BIT(9), BSS_CHANGED_CQM = BIT(10), BSS_CHANGED_ARP_FILTER = BIT(12), BSS_CHANGED_QOS = BIT(13), BSS_CHANGED_PS = BIT(17), BSS_CHANGED_P2P_PS = BIT(19), BSS_CHANGED_BEACON_INFO = BIT(20), BSS_CHANGED_MU_GROUPS = BIT(23), BSS_CHANGED_MCAST_RATE = BIT(25), BSS_CHANGED_HE_OBSS_PD = BIT(28), BSS_CHANGED_HE_BSS_COLOR = BIT(29), BSS_CHANGED_FTM_RESPONDER = BIT(26), BSS_CHANGED_TPE = BIT(33 - 3) };
struct ieee80211_ops {
	void (*tx)(struct ieee80211_hw *, struct ieee80211_tx_control *, struct sk_buff *);
	void (*wake_tx_queue)(struct ieee80211_hw *, struct ieee80211_txq *);
	int (*start)(struct ieee80211_hw *); void (*stop)(struct ieee80211_hw *, bool);
	int (*config)(struct ieee80211_hw *, u32); int (*add_interface)(struct ieee80211_hw *, struct ieee80211_vif *); int (*change_interface)(struct ieee80211_hw *, struct ieee80211_vif *, enum nl80211_iftype, bool); void (*remove_interface)(struct ieee80211_hw *, struct ieee80211_vif *);
	void (*configure_filter)(struct ieee80211_hw *, unsigned, unsigned *, u64);
	void (*vif_cfg_changed)(struct ieee80211_hw *, struct ieee80211_vif *, u64); void (*link_info_changed)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_bss_conf *, u64);
	int (*start_ap)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_bss_conf *); void (*stop_ap)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_bss_conf *);
	int (*set_tim)(struct ieee80211_hw *, struct ieee80211_sta *, bool); int (*conf_tx)(struct ieee80211_hw *, struct ieee80211_vif *, unsigned, u16, const struct ieee80211_tx_queue_params *);
	int (*sta_state)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, enum ieee80211_sta_state, enum ieee80211_sta_state);
	/* Older pairs of the two calls above. A driver offers one or the other. */
	void (*bss_info_changed)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_bss_conf *, u64);
	int (*sta_add)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *); int (*sta_remove)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *);
	bool (*can_aggregate_in_amsdu)(struct ieee80211_hw *, struct sk_buff *, struct sk_buff *);
	int (*set_key)(struct ieee80211_hw *, enum set_key_cmd, struct ieee80211_vif *, struct ieee80211_sta *, struct ieee80211_key_conf *);
	int (*ampdu_action)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_ampdu_params *); int (*get_survey)(struct ieee80211_hw *, int, void *); int (*set_rts_threshold)(struct ieee80211_hw *, u32);
	void (*sta_statistics)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, struct station_info *); void (*flush)(struct ieee80211_hw *, struct ieee80211_vif *, u32, bool); int (*set_bitrate_mask)(struct ieee80211_hw *, struct ieee80211_vif *, const struct cfg80211_bitrate_mask *);
	int (*set_antenna)(struct ieee80211_hw *, u32, u32); int (*get_antenna)(struct ieee80211_hw *, u32 *, u32 *);
	void (*sw_scan_start)(struct ieee80211_hw *, struct ieee80211_vif *, const u8 *); void (*sw_scan_complete)(struct ieee80211_hw *, struct ieee80211_vif *);
	void (*reconfig_complete)(struct ieee80211_hw *, enum ieee80211_reconfig_type); int (*hw_scan)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_scan_request *); void (*cancel_hw_scan)(struct ieee80211_hw *, struct ieee80211_vif *);
	int (*add_chanctx)(struct ieee80211_hw *, struct ieee80211_chanctx_conf *); void (*remove_chanctx)(struct ieee80211_hw *, struct ieee80211_chanctx_conf *); void (*change_chanctx)(struct ieee80211_hw *, struct ieee80211_chanctx_conf *, u32);
	int (*assign_vif_chanctx)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_bss_conf *, struct ieee80211_chanctx_conf *); void (*unassign_vif_chanctx)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_bss_conf *, struct ieee80211_chanctx_conf *); int (*switch_vif_chanctx)(struct ieee80211_hw *, struct ieee80211_vif_chanctx_switch *, int, enum ieee80211_chanctx_switch_mode);
	int (*remain_on_channel)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_channel *, int, enum ieee80211_roc_type); int (*cancel_remain_on_channel)(struct ieee80211_hw *, struct ieee80211_vif *);
	void (*sta_rc_update)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, u32); int (*set_sar_specs)(struct ieee80211_hw *, const struct cfg80211_sar_specs *); void (*link_sta_rc_update)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_link_sta *, u32); int (*set_tid_config)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, struct cfg80211_tid_config *); int (*reset_tid_config)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, u8); bool (*can_activate_links)(struct ieee80211_hw *, struct ieee80211_vif *, u16); int (*change_vif_links)(struct ieee80211_hw *, struct ieee80211_vif *, u16, u16, struct ieee80211_bss_conf **); int (*change_sta_links)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, u16, u16);
	void (*mgd_prepare_tx)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_prep_tx_info *); void (*mgd_complete_tx)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_prep_tx_info *);
	void (*rfkill_poll)(struct ieee80211_hw *); int (*suspend)(struct ieee80211_hw *, struct cfg80211_wowlan *); int (*resume)(struct ieee80211_hw *); void (*set_wakeup)(struct ieee80211_hw *, bool); void (*set_rekey_data)(struct ieee80211_hw *, struct ieee80211_vif *, void *);
};
/* Marks drivers without native channel contexts. */
int ieee80211_emulate_add_chanctx(struct ieee80211_hw *, struct ieee80211_chanctx_conf *);
void ieee80211_emulate_remove_chanctx(struct ieee80211_hw *, struct ieee80211_chanctx_conf *);
void ieee80211_emulate_change_chanctx(struct ieee80211_hw *, struct ieee80211_chanctx_conf *, u32);
int ieee80211_emulate_switch_vif_chanctx(struct ieee80211_hw *, struct ieee80211_vif_chanctx_switch *, int, enum ieee80211_chanctx_switch_mode);

/* ---- services offered to drivers ---- */
struct ieee80211_hw *ieee80211_alloc_hw(size_t priv, const struct ieee80211_ops *);
void ieee80211_free_hw(struct ieee80211_hw *);
int ieee80211_register_hw(struct ieee80211_hw *);
void ieee80211_unregister_hw(struct ieee80211_hw *);
void ieee80211_rx_napi(struct ieee80211_hw *, struct ieee80211_sta *, struct sk_buff *, struct napi_struct *);
void ieee80211_tx_status_ni(struct ieee80211_hw *, struct sk_buff *);
/* Both interrupt polling and status delivery run on the station worker. */
#define ieee80211_tx_status_irqsafe ieee80211_tx_status_ni
void ieee80211_free_txskb(struct ieee80211_hw *, struct sk_buff *);
void ieee80211_scan_completed(struct ieee80211_hw *, struct cfg80211_scan_info *);
void ieee80211_connection_loss(struct ieee80211_vif *);
void ieee80211_beacon_loss(struct ieee80211_vif *);
void ieee80211_cqm_rssi_notify(struct ieee80211_vif *, int event, s32 level, gfp_t);
enum nl80211_cqm_rssi_threshold_event { NL80211_CQM_RSSI_THRESHOLD_EVENT_LOW, NL80211_CQM_RSSI_THRESHOLD_EVENT_HIGH };
void ieee80211_restart_hw(struct ieee80211_hw *);
void ieee80211_ready_on_channel(struct ieee80211_hw *);
void ieee80211_remain_on_channel_expired(struct ieee80211_hw *);
void ieee80211_stop_queues(struct ieee80211_hw *);
void ieee80211_wake_queues(struct ieee80211_hw *);
/* One stream at the basic rates needs no agreement about antennas. */
#define ieee80211_request_smps(v, l, m) ((void)(v), (void)(m))
/* The system keeps fewer frames in flight than any ring holds. */
#define ieee80211_stop_queue(h, q) ((void)(h), (void)(q))
#define ieee80211_wake_queue(h, q) ((void)(h), (void)(q))
struct ieee80211_sta *ieee80211_find_sta_by_ifaddr(struct ieee80211_hw *, const u8 *, const u8 *);
struct ieee80211_sta *ieee80211_find_sta(struct ieee80211_vif *, const u8 *);
void ieee80211_iterate_active_interfaces_atomic(struct ieee80211_hw *, u32, void (*)(void *, u8 *, struct ieee80211_vif *), void *);
#define ieee80211_iterate_active_interfaces ieee80211_iterate_active_interfaces_atomic
#define IEEE80211_IFACE_ITER_NORMAL 0
#define IEEE80211_IFACE_ITER_RESUME_ALL BIT(0)
void ieee80211_iterate_stations_atomic(struct ieee80211_hw *, void (*)(void *, struct ieee80211_sta *), void *);
void ieee80211_iter_keys_rcu(struct ieee80211_hw *, struct ieee80211_vif *, void (*)(struct ieee80211_hw *, struct ieee80211_vif *, struct ieee80211_sta *, struct ieee80211_key_conf *, void *), void *);
#define ieee80211_iter_keys ieee80211_iter_keys_rcu
struct sk_buff *ieee80211_tx_dequeue_ni(struct ieee80211_hw *, struct ieee80211_txq *);
#define ieee80211_tx_dequeue ieee80211_tx_dequeue_ni
void ieee80211_txq_schedule_start(struct ieee80211_hw *, u8 ac);
#define ieee80211_txq_schedule_end(h, a) ((void)(h))
struct ieee80211_txq *ieee80211_next_txq(struct ieee80211_hw *, u8 ac);
void ieee80211_return_txq(struct ieee80211_hw *, struct ieee80211_txq *, bool);
void ieee80211_schedule_txq(struct ieee80211_hw *, struct ieee80211_txq *);
void ieee80211_stop_tx_ba_cb_irqsafe(struct ieee80211_vif *, const u8 *, u16 tid);
void ieee80211_txq_get_depth(struct ieee80211_txq *, unsigned long *, unsigned long *);
int ieee80211_start_tx_ba_session(struct ieee80211_sta *, u16 tid, u16 timeout);
int ieee80211_stop_tx_ba_session(struct ieee80211_sta *, u16 tid);
struct sk_buff *ieee80211_nullfunc_get(struct ieee80211_hw *, struct ieee80211_vif *, int link, bool qos);
struct sk_buff *ieee80211_pspoll_get(struct ieee80211_hw *, struct ieee80211_vif *);
struct sk_buff *ieee80211_probereq_get(struct ieee80211_hw *, const u8 *, const u8 *, size_t, size_t);
#define ieee80211_proberesp_get(h, v) ((struct sk_buff *)NULL)
#define ieee80211_beacon_get_tim(h, v, a, b, l) ((struct sk_buff *)NULL)
#define ieee80211_queue_work(h, w) schedule_work(w)
#define ieee80211_queue_delayed_work(h, w, d) schedule_delayed_work(w, d)
void lx_regulatory_hint(struct wiphy *, const char *);
#define regulatory_hint(w, a) (lx_regulatory_hint(w, a), 0)
#define wiphy_rfkill_set_hw_state(w, b) lx_rfkill(w, b)
void lx_rfkill(struct wiphy *, bool blocked);
#define wiphy_rfkill_start_polling(w) ((void)(w))
#define wiphy_rfkill_stop_polling(w) ((void)(w))
#define cfg80211_bss_iter(w, c, f, d) ((void)(f))
#define ieee80211_gtk_rekey_notify(...) do { } while (0)
#define LED_OFF 0
#define LED_ON 1

/* ---- trigger frames, IEEE 802.11ax 9.3.1.22 ---- */
#define IEEE80211_TRIGGER_TYPE_MASK 0xf
#define IEEE80211_TRIGGER_TYPE_BASIC 0
#define IEEE80211_TRIGGER_TYPE_MU_BAR 2
#define IEEE80211_TRIGGER_ULBW_MASK 0xc0000
#define IEEE80211_TRIGGER_ULBW_160_80P80MHZ 3

/* ---- monitor mode is not offered, field numbers per radiotap.org ---- */
enum { IEEE80211_RADIOTAP_USIG_TLV = 33, IEEE80211_RADIOTAP_EHT_USIG = 33, IEEE80211_RADIOTAP_EHT = 34 };
enum { IEEE80211_RADIOTAP_MCS_HAVE_FEC = 0x10, IEEE80211_RADIOTAP_MCS_HAVE_STBC = 0x20, IEEE80211_RADIOTAP_VHT_KNOWN_STBC = 1 };
enum { IEEE80211_RADIOTAP_HE_DATA1_DATA_MCS_KNOWN = 0x20, IEEE80211_RADIOTAP_HE_DATA1_CODING_KNOWN = 0x80, IEEE80211_RADIOTAP_HE_DATA1_STBC_KNOWN = 0x200, IEEE80211_RADIOTAP_HE_DATA1_BW_RU_ALLOC_KNOWN = 0x4000, IEEE80211_RADIOTAP_HE_DATA2_GI_KNOWN = 2 };
enum { IEEE80211_RADIOTAP_EHT_USIG_COMMON_BW_KNOWN = 2, IEEE80211_RADIOTAP_EHT_USIG_COMMON_BW = 0x38000, IEEE80211_RADIOTAP_EHT_USIG_COMMON_BW_20MHZ = 0, IEEE80211_RADIOTAP_EHT_USIG_COMMON_BW_40MHZ, IEEE80211_RADIOTAP_EHT_USIG_COMMON_BW_80MHZ, IEEE80211_RADIOTAP_EHT_USIG_COMMON_BW_160MHZ, IEEE80211_RADIOTAP_EHT_USIG_COMMON_BW_320MHZ_1 };
enum { IEEE80211_RADIOTAP_EHT_KNOWN_GI = 2, IEEE80211_RADIOTAP_EHT_DATA0_GI = 0x180, IEEE80211_RADIOTAP_EHT_USER_INFO_MCS_KNOWN = 2, IEEE80211_RADIOTAP_EHT_USER_INFO_CODING_KNOWN = 4, IEEE80211_RADIOTAP_EHT_USER_INFO_NSS_KNOWN_O = 0x10, IEEE80211_RADIOTAP_EHT_USER_INFO_CODING = 0x80000, IEEE80211_RADIOTAP_EHT_USER_INFO_MCS = 0xf00000, IEEE80211_RADIOTAP_EHT_USER_INFO_NSS_O = 0xf000000 };
struct ieee80211_radiotap_he { __le16 data1, data2, data3, data4, data5, data6; };
struct ieee80211_radiotap_tlv { __le16 type, len; u8 data[]; };
struct ieee80211_radiotap_eht { __le32 known, data[9], user_info[]; };
struct ieee80211_radiotap_eht_usig { __le32 common, value, mask; };
