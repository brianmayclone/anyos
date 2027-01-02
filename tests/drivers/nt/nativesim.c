// SPDX-License-Identifier: MIT
// A Wi-Fi driver from before WDI, without hardware. The network "nativ" is open
// and sends every frame back. "nativ2" is protected: the driver plays the access
// point, runs the whole WPA2 handshake and compares the keys that it gets. With
// another password it hangs up as an access point does. Every request, structure
// and frame is checked; a violation stops the test with a bug check.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long long u64;
#define IN __declspec(dllimport)
IN u32 NdisMRegisterMiniportDriver(void *, void *, void *, void *, void **);
IN u32 NdisMSetMiniportAttributes(void *, void *);
IN void NdisMOidRequestComplete(void *, void *, u32);
IN void NdisMIndicateStatusEx(void *, void *);
IN void NdisMIndicateReceiveNetBufferLists(void *, void *, u32, u32, u32);
IN void NdisMSendNetBufferListsComplete(void *, void *, u32);
IN void *NdisAllocateMemoryWithTagPriority(void *, u32, u32, u32);
IN void NdisFreeMemory(void *, u32, u32);
IN void KeBugCheckEx(u32, u64, u64, u64, u64);

int _fltused;
void *memset(void *d, int c, u64 n) { u8 *p = d; while (n--) *p++ = (u8)c; return d; }
void *memcpy(void *d, const void *s, u64 n) { u8 *p = d; const u8 *q = s; while (n--) *p++ = *q++; return d; }
#define AT(t, p, o) (*(t *)((u8 *)(p) + (o)))
#define CHECK(x) do { if (!(x)) KeBugCheckEx(0x4e415449, __LINE__, 0, 0, 0); } while (0)
static int same(const void *a, const void *b, u32 n) { const u8 *p = a, *q = b; while (n--) if (*p++ != *q++) return 0; return 1; }

// PBKDF2 of "test-only-1" and "nativ2"
static const u8 pmk[32] = {216,44,235,10,72,92,49,181,145,140,0,240,129,194,116,80,181,195,217,189,199,244,19,157,106,17,225,164,208,46,186,46};

// ---- what the access point computes ------------------------------------------------
static u32 rol(u32 v, int n) { return v << n | v >> (32 - n); }
static void sha1_block(u32 *h, const u8 *p) {
	u32 w[80], a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
	for (int i = 0; i < 16; i++) w[i] = (u32)p[i * 4] << 24 | p[i * 4 + 1] << 16 | p[i * 4 + 2] << 8 | p[i * 4 + 3];
	for (int i = 16; i < 80; i++) w[i] = rol(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
	for (int i = 0; i < 80; i++) {
		u32 f = i < 20 ? (b & c) | (~b & d) : i < 40 ? b ^ c ^ d : i < 60 ? (b & c) | (b & d) | (c & d) : b ^ c ^ d;
		u32 k = i < 20 ? 0x5a827999 : i < 40 ? 0x6ed9eba1 : i < 60 ? 0x8f1bbcdc : 0xca62c1d6;
		u32 t = rol(a, 5) + f + e + k + w[i];
		e = d; d = c; c = rol(b, 30); b = a; a = t;
	}
	h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e;
}
// Messages of up to 400 bytes
static void sha1(const u8 *head, const u8 *data, u32 n, u8 *out) {
	static u8 m[512];
	u32 h[5] = {0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0}, all = 64 + n, full = (all + 9 + 63) / 64 * 64;
	CHECK(full <= sizeof m);
	memset(m, 0, sizeof m);
	memcpy(m, head, 64);
	memcpy(m + 64, data, n);
	m[all] = 0x80;
	m[full - 2] = (u8)(all * 8 >> 8);
	m[full - 1] = (u8)(all * 8);
	for (u32 i = 0; i < full; i += 64) sha1_block(h, m + i);
	for (int i = 0; i < 20; i++) out[i] = (u8)(h[i / 4] >> (24 - i % 4 * 8));
}
static void hmac(const u8 *key, u32 k, const u8 *data, u32 n, u8 *out) {
	u8 in[64], ou[64], first[20];
	for (u32 i = 0; i < 64; i++) { u8 b = i < k ? key[i] : 0; in[i] = b ^ 0x36; ou[i] = b ^ 0x5c; }
	sha1(in, data, n, first);
	sha1(ou, first, 20, out);
}
static u8 box[256];
static u8 twice(u8 v) { return (u8)(v << 1 ^ (v & 0x80 ? 0x1b : 0)); }
static void make_box(void) {
	u8 p = 1, q = 1;
	do {
		p = p ^ twice(p);
		q ^= q << 1; q ^= q << 2; q ^= q << 4;
		if (q & 0x80) q ^= 9;
		box[p] = q ^ (u8)(q << 1 | q >> 7) ^ (u8)(q << 2 | q >> 6) ^ (u8)(q << 3 | q >> 5) ^ (u8)(q << 4 | q >> 4) ^ 0x63;
	} while (p != 1);
	box[0] = 0x63;
}
static void aes(const u8 *key, u8 *s) {
	u8 k[176], t[16], r = 1;
	memcpy(k, key, 16);
	for (int i = 16; i < 176; i += 4) {
		u8 v[4];
		memcpy(v, k + i - 4, 4);
		if (i % 16 == 0) {
			u8 first = v[0];
			v[0] = box[v[1]] ^ r; v[1] = box[v[2]]; v[2] = box[v[3]]; v[3] = box[first];
			r = twice(r);
		}
		for (int j = 0; j < 4; j++) k[i + j] = k[i + j - 16] ^ v[j];
	}
	for (int i = 0; i < 16; i++) s[i] ^= k[i];
	for (int round = 1; round <= 10; round++) {
		for (int i = 0; i < 16; i++) t[i] = box[s[(i + i % 4 * 4) % 16]];
		for (int c = 0; c < 16; c += 4) {
			u8 all = t[c] ^ t[c + 1] ^ t[c + 2] ^ t[c + 3];
			for (int i = 0; i < 4; i++) {
				u8 v = t[c + i];
				if (round < 10) v ^= all ^ twice(t[c + i] ^ t[c + (i + 1) % 4]);
				s[c + i] = v ^ k[round * 16 + c + i];
			}
		}
	}
}
static void wrap(const u8 *kek, const u8 *in, u32 n, u8 *out) {
	u8 b[16];
	memset(b, 0xa6, 8);
	memcpy(out + 8, in, n);
	for (u32 j = 0, t = 1; j < 6; j++)
		for (u32 i = 8; i <= n; i += 8, t++) {
			memcpy(b + 8, out + i, 8);
			aes(kek, b);
			b[7] ^= (u8)t;
			memcpy(out + i, b + 8, 8);
		}
	memcpy(out, b, 8);
}

// ---- driver ----------------------------------------------------------------------------
static void *miniport;
static const u8 own[6] = {2, 0, 0, 0, 0x52, 1}, ap[6] = {2, 0, 0, 0, 0x52, 2};
static u8 peer[6];
static int stage;        // made, station mode, reset, radio on, connected
static u32 radios;       // switched on, as bits
static u32 radio, filter, login, cipher, group, only_encrypted, exempt, named, aimed, kind;
static u32 secure, step; // messages of the handshake so far
static u8 ptk[60], replay;
static const u8 gtk[16] = {1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16};
static u32 keys;
static const u8 rsn[] = {48,20, 1,0, 0,15,172,4, 1,0, 0,15,172,4, 1,0, 0,15,172,2, 0,0};

static void report(u32 code, void *data, u32 n) {
	u8 s[0x60];
	memset(s, 0, sizeof s);
	AT(u32, s, 0) = 0x00580198;
	AT(void *, s, 8) = miniport;
	AT(u32, s, 0x14) = 0x40030000 | code;
	AT(void *, s, 0x30) = data;
	AT(u32, s, 0x38) = n;
	NdisMIndicateStatusEx(miniport, s);
}
static void gone(u32 reason) {
	u8 d[0x18];
	memset(d, 0, sizeof d);
	AT(u32, d, 0) = 0x00180180;
	memcpy(d + 4, peer, 6);
	AT(u32, d, 0xc) = reason;
	stage = 4;
	keys = 0;
	report(8, d, sizeof d);
}
static u32 network(u8 *e, int i) {
	static const u8 elements[] = {0,6,'n','a','t','i','v','2', 1,4,0x82,0x84,0x8b,0x96, 3,1,6};
	memset(e, 0, 0x40);
	AT(u32, e, 4) = i & 1 ? 2437 : 2437000; // the unit differs between drivers
	memcpy(e + 0x10, ap, 6);
	e[0x14] = (u8)(0x52 + i);
	AT(u32, e, 0x18) = 1;
	AT(u32, e, 0x1c) = (u32)(-50 - i);
	AT(u32, e, 0x20) = 90;
	e[0x24] = 1;
	AT(u16, e, 0x26) = 100;
	AT(u16, e, 0x38) = i ? 0x11 : 1;
	u32 n = sizeof elements;
	memcpy(e + 0x40, elements, n);
	if (i == 0) { e[0x41] = 5; memcpy(e + 0x47, elements + 8, n - 8); n--; }
	if (i > 1) e[0x47] = (u8)('a' + i);
	if (i) { memcpy(e + 0x40 + n, rsn, sizeof rsn); n += sizeof rsn; }
	AT(u32, e, 0x3c) = n;
	return 0x40 + n;
}
static void bounce(const u8 *frame, u32 n) {
	u8 *l = NdisAllocateMemoryWithTagPriority(miniport, 0x300 + n, 0, 0);
	if (!l) return;
	memset(l, 0, 0x300);
	u8 *b = l + 0x100, *d = l + 0x200, *data = l + 0x300;
	AT(void *, l, 8) = b;
	AT(void *, b, 8) = d;
	AT(u64, b, 0x18) = n;
	AT(void *, b, 0x20) = d;
	AT(void *, d, 0x18) = data;
	AT(u32, d, 0x28) = n;
	memcpy(data, frame, n);
	NdisMIndicateReceiveNetBufferLists(miniport, l, 0, 1, 0);
}
// A frame of the access point to this station
static void deliver(const u8 *source, const u8 *body, u32 n) {
	static u8 f[1600];
	memset(f, 0, 24);
	f[0] = 8; f[1] = 2;
	memcpy(f + 4, own, 6);
	memcpy(f + 10, peer, 6);
	memcpy(f + 16, source, 6);
	memcpy(f + 24, body, n);
	bounce(f, 24 + n);
}
static void say(int message) {
	u8 b[8 + 99 + 56], *e = b + 8, *mic = e + 81;
	u32 more = message == 3 ? 56 : 0;
	memset(b, 0, sizeof b);
	b[0] = b[1] = 0xaa; b[2] = 3; b[6] = 0x88; b[7] = 0x8e;
	e[0] = 2; e[1] = 3; e[3] = (u8)(95 + more); e[4] = 2;
	e[5] = message == 3 ? 0x13 : 0; e[6] = message == 3 ? 0xca : 0x8a;
	e[8] = 16;
	e[16] = ++replay;
	memset(e + 17, 0x5a, 32);
	e[98] = (u8)more;
	if (more) {
		u8 data[48], out[20];
		static const u8 kde[] = {0xdd,22, 0,15,172,1, 1,0};
		memcpy(data, rsn, 22);
		memcpy(data + 22, kde, 8);
		memcpy(data + 30, gtk, 16);
		data[46] = 0xdd; data[47] = 0;
		wrap(ptk + 16, data, 48, e + 99);
		hmac(ptk, 16, e, 99 + more, out);
		memcpy(mic, out, 16);
	}
	// Frames in the clear pass only with the exemption.
	CHECK(exempt && (filter & 1));
	deliver(peer, b, 8 + 99 + more);
}
static void derive(const u8 *nonce) {
	static u8 m[101];
	u8 out[20];
	memcpy(m, "Pairwise key expansion", 23);
	memcpy(m + 23, own, 6);       // the smaller one of both
	memcpy(m + 29, peer, 6);
	u8 mine[32];
	memset(mine, 0x5a, 32);
	int less = 0;
	for (int i = 0; i < 32; i++) if (mine[i] != nonce[i]) { less = mine[i] < nonce[i]; break; }
	memcpy(m + 35, less ? mine : nonce, 32);
	memcpy(m + 67, less ? nonce : mine, 32);
	for (int i = 0; i < 3; i++) {
		m[99] = (u8)i;
		hmac(pmk, 32, m, 100, out);
		memcpy(ptk + i * 20, out, 20);
	}
}
static void heard(const u8 *e, u32 n) {
	static u8 copy[256];
	u8 out[20];
	u32 info = e[5] << 8 | e[6];
	CHECK(n >= 99 && n <= sizeof copy && e[1] == 3 && e[16] == replay);
	if (step == 1) {
		CHECK(info == 0x10a && e[98] == sizeof rsn && same(e + 99, rsn, sizeof rsn));
		derive(e + 17);
	} else CHECK(step == 2 && info == 0x30a && !e[98]);
	memcpy(copy, e, n);
	memset(copy + 81, 0, 16);
	hmac(ptk, 16, copy, n, out);
	if (!same(out, e + 81, 16)) { CHECK(step == 1); gone(0x1000f); return; }
	if (++step == 2) say(3);
}
static void connected(void) {
	u8 d[0x60 + 64], done[8] = {0x80, 1, 8, 0};
	static const u8 request[] = {0x11,0, 10,0, 0,6,'n','a','t','i','v','2', 1,1,0x82};
	memset(d, 0, sizeof d);
	AT(u32, d, 0) = 0x00600180;
	memcpy(d + 4, peer, 6);
	AT(u32, d, 0x14) = 0x60;
	AT(u32, d, 0x18) = sizeof request + sizeof rsn;
	memcpy(d + 0x60, request, sizeof request);
	memcpy(d + 0x60 + sizeof request, rsn, sizeof rsn);
	stage = 5;
	step = 0;
	keys = 0;
	report(3, d, sizeof d);
	report(5, done, 8);
	if (secure) { step = 1; say(1); }
}
static void head(const u8 *b, u32 n, u32 entry) {
	CHECK(n >= 12 + entry && b[0] == 0x80 && b[1] == 1 && AT(u16, b, 2) >= 12 + entry && AT(u32, b, 4) == 1 && AT(u32, b, 8) == 1);
}
static u32 request(void *adapter, u8 *r) {
	u32 type = AT(u32, r, 4), oid = AT(u32, r, 0x20), n = AT(u32, r, 0x30), room = AT(u32, r, 0x34);
	u8 *b = AT(u8 *, r, 0x28);
	CHECK(adapter == &stage && r[0] == 0x96 && (type == 1 || type == 12));
	CHECK((oid == 0x0d010310 || oid == 0x0e010179) == (type == 12));
	switch (oid) {
	case 0x0d010308: CHECK(stage == 1 && n == 8 && !AT(u32, b, 0) && AT(u32, b, 4) == 4); stage = 2; break;
	case 0x0d010310:
		CHECK(stage == 2 && n == 12 && room >= 8 && AT(u32, b, 0) == 3 && same(b + 4, own, 6) && b[10] == 1);
		AT(u32, b, 0) = 4; AT(u32, b, 4) = 0;
		stage = 3;
		break;
	case 0x0e010192: CHECK(stage >= 3 && n == 4 && AT(u32, b, 0) < 2); radio = AT(u32, b, 0); break;
	case 0x0d010311: CHECK(n >= 1 && b[0] == 1); radios |= 1 << radio; if (radios == 3) stage = 4; break;
	case 0x0d01030b:
		CHECK(stage == 4 && n >= 0x3c && AT(u32, b, 0) && AT(u32, b, 4) == ~0u && AT(u16, b, 8) == 0xffff);
		CHECK(AT(u32, b, 0xc) == 3 && !b[0x10] && AT(u32, b, 0x18) == 1 && 0x38 + AT(u32, b, 0x14) + 36 <= n);
		CHECK(!AT(u32, b, 0x38 + AT(u32, b, 0x14)) && !b[0x1c] && !AT(u32, b, 0x2c) && !AT(u32, b, 0x34));
		{ u32 status = 0; report(0, &status, 4); }
		break;
	case 0x0e010179: {
		CHECK(stage == 4 && n == 3 && room >= 64 * 1024);
		u32 at = 12;
		for (int i = 0; i < 24; i++) at += network(b + at, i);
		AT(u32, b, 0) = 0x00100180;
		AT(u32, b, 4) = AT(u32, b, 8) = at - 12;
		break;
	}
	case 0x0e010178: CHECK(n == 4 && AT(u32, b, 0) == 3); break;
	case 0x0e010191: head(b, n, 4); CHECK(AT(u32, b, 12) == ~0u); break;
	case 0x0e01017f: CHECK(n == 4); kind = AT(u32, b, 0); break;
	case 0x0e01017c:
		head(b, n, 36);
		named = AT(u32, b, 12);
		CHECK((named == 5 || named == 6) && same(b + 16, "nativ2", named));
		break;
	case 0x0e01017e: head(b, n, 6); memcpy(peer, b + 12, 6); aimed = 1; break;
	case 0x0e010185: head(b, n, 4); login = AT(u32, b, 12); break;
	case 0x0e010187: head(b, n, 4); cipher = AT(u32, b, 12); break;
	case 0x0e010189: head(b, n, 4); group = AT(u32, b, 12); break;
	case 0x0e010182: CHECK(n == 1); only_encrypted = b[0]; break;
	case 0x0e010184: head(b, n, 6); CHECK(b[12] == 0x88 && b[13] == 0x8e && AT(u16, b, 14) == 2 && AT(u16, b, 16) == 1); exempt = 1; break;
	case 0x0001010e: CHECK(n == 4); filter = AT(u32, b, 0); CHECK((filter & 9) == 9 && (filter & 6) && !(filter & 0x20)); break;
	case 0x0e010181:
		CHECK(stage == 4 && !n && aimed && kind == 1 && filter && peer[5] == ap[5]);
		secure = named == 6;
		CHECK(peer[4] == 0x52 + secure && only_encrypted == secure);
		CHECK(secure ? login == 7 && cipher == 4 && group == 4 && exempt : login == 1 && !cipher && !group);
		connected();
		break;
	case 0x0e01018e: CHECK(!n); stage = 4; keys = 0; break;
	case 0x0e01018c: {
		CHECK(n >= 12 + 0x18 && b[0] == 0x80 && b[1] == 1 && AT(u32, b, 4) == AT(u32, b, 8) && 12 + AT(u32, b, 4) <= n);
		const u8 *k = b + 12;
		CHECK(same(k, peer, 6) && AT(u32, k, 8) == 4 && AT(u32, k, 12) == 3);
		if (k[16]) { keys &= ~1; break; }
		CHECK(step == 3 && AT(u16, k, 0x12) == 28 && 0x14 + 28 <= AT(u32, b, 4));
		CHECK(AT(u32, k, 0x14 + 8) == 16 && same(k + 0x14 + 12, ptk + 32, 16));
		keys |= 1;
		break;
	}
	case 0x0e01018b:
		CHECK(n >= 0x16 + 28 && b[0] == 0x80 && AT(u32, b, 4) == 1 && AT(u32, b, 8) == 4 && same(b + 12, peer, 6) && !b[0x12]);
		CHECK(step == 3 && AT(u16, b, 0x14) == 28 && AT(u32, b, 0x16 + 8) == 16 && same(b + 0x16 + 12, gtk, 16));
		keys |= 2;
		break;
	default: CHECK(0);
	}
	// Every second answer comes later, as real drivers do it.
	static int late;
	if (++late & 1) return 0;
	NdisMOidRequestComplete(miniport, r, 0);
	return 0x103;
}
static void send(void *adapter, u8 *first, u32 port, u32 flags) {
	CHECK(adapter == &stage && first);
	for (u8 *l = first; l; l = AT(u8 *, l, 0)) {
		u8 *c = AT(u8 *, l, 0xc0), *b = AT(u8 *, l, 8), *d = AT(u8 *, b, 8);
		u32 n = AT(u32, b, 0x18);
		const u8 *f = AT(u8 *, d, 0x18) + AT(u32, b, 0x10);
		CHECK(c && c[0] == 0x80 && c[1] == 1 && AT(u16, c, 2) == 0x20 && AT(u32, c, 8) == ~0u && !AT(u64, c, 16) && !AT(u32, c, 24));
		CHECK(n >= 32 && f[0] == 8 && f[1] == 1 && same(f + 10, own, 6) && f[24] == 0xaa);
		if (stage != 5) continue; // after the end
		CHECK(same(f + 4, peer, 6));
		if (f[30] == 0x88 && f[31] == 0x8e) {
			CHECK(secure && AT(u16, c, 4) == 2 && !keys);
			heard(f + 32, n - 32);
			continue;
		}
		CHECK(!AT(u16, c, 4) && (!secure || keys == 3));
		const u8 *source = f[16] & 1 ? peer : f + 16;
		deliver(source, f + 24, n - 24);
	}
	NdisMSendNetBufferListsComplete(miniport, first, 0);
}
static void give_back(void *adapter, u8 *list, u32 flags) {
	CHECK(adapter == &stage);
	while (list) { u8 *next = AT(u8 *, list, 0); NdisFreeMemory(list, 0, 0); list = next; }
}
static u32 initialize(void *handle, void *context, void *parameters) {
	static u8 a[0x100];
	CHECK(!stage && parameters);
	miniport = handle;
	make_box();
	AT(u32, a, 0) = 0x0020019e;
	AT(void *, a, 8) = &stage;
	CHECK(!NdisMSetMiniportAttributes(handle, a));
	memset(a, 0, sizeof a);
	AT(u32, a, 0) = 0x00f0029f;
	AT(u32, a, 8) = 16;          // native 802.11
	AT(u32, a, 0x38) = 2;
	memcpy(a + 0x7e, own, 6);
	CHECK(!NdisMSetMiniportAttributes(handle, a));
	memset(a, 0, sizeof a);
	AT(u32, a, 0) = 0x003801a1;
	AT(u32, a, 4) = 4;
	AT(u32, a, 20) = 2;
	CHECK(!NdisMSetMiniportAttributes(handle, a));
	stage = 1;
	return 0;
}
static u32 begin(void *adapter, void *parameters) { CHECK(adapter == &stage); return 0; }
static void nothing(void) {}
u32 DriverEntry(void *driver, void *registry) {
#ifdef HANG
	for (volatile int forever = 1; forever;) {} // the computer has to start all the same
#endif
	static u8 mini[0x98];
	static void *handle;
	AT(u32, mini, 0) = 0x0098028a;
	mini[4] = 6;
	mini[5] = 30;
	AT(void *, mini, 0x18) = initialize;
	AT(void *, mini, 0x20) = nothing;
	AT(void *, mini, 0x28) = nothing;
	AT(void *, mini, 0x30) = begin;
	AT(void *, mini, 0x38) = begin;
	AT(void *, mini, 0x40) = request;
	AT(void *, mini, 0x48) = send;
	AT(void *, mini, 0x50) = give_back;
	return NdisMRegisterMiniportDriver(driver, registry, &miniport, mini, &handle);
}
