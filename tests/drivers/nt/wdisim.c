// SPDX-License-Identifier: MIT
// A WDI Wi-Fi driver without hardware. It offers one open network and sends
// every frame back to its sender. The network "wdisa1" is protected: it starts
// the key exchange, wants its own security element back and then hangs up. The
// network "wdisa2" allows only WPA3: the driver asks for the first frame of the
// exchange and then reports a wrong password. It checks the order of calls, the messages
// and the layout of frames, and stops the test with a bug check otherwise.
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long long u64;
#define IN __declspec(dllimport)
IN u32 NdisMRegisterWdiMiniportDriver(void *, void *, void *, void *, void *, void **);
IN void NdisMOidRequestComplete(void *, void *, u32);
IN void NdisMIndicateStatusEx(void *, void *);
IN void *NdisAllocateMemoryWithTagPriority(void *, u32, u32, u32);
IN void KeBugCheckEx(u32, u64, u64, u64, u64);

int _fltused;
void *memset(void *d, int c, u64 n) { u8 *p = d; while (n--) *p++ = (u8)c; return d; }
void *memcpy(void *d, const void *s, u64 n) { u8 *p = d; const u8 *q = s; while (n--) *p++ = *q++; return d; }
#define AT(t, p, o) (*(t *)((u8 *)(p) + (o)))
#define CHECK(x) do { if (!(x)) KeBugCheckEx(0x57444953, __LINE__, 0, 0, 0); } while (0)

static void *miniport, *path;
static u8 api[0x8c];
static const u8 own[6] = {2, 0, 0, 0, 0x51, 1}, ap[6] = {2, 0, 0, 0, 0x51, 2};
enum { PORT = 1, PEER = 7 };
static int stage;             // allocated, opened, started, port, associated
static void *waiting[64];     // received frames that the system has to fetch
static u32 head, tail, lent;
typedef void (*opened_t)(void *, u32);
static opened_t opened;

// ---- messages ----------------------------------------------------------------
static u8 out[2048];
static u32 used;
static void begin(u16 port) { memset(out, 0, 16); AT(u16, out, 0) = port; used = 16; }
static void put(const void *p, u32 n) { memcpy(out + used, p, n); used += n; }
static u32 open_field(u16 id) { u16 h[2] = {id, 0}; put(h, 4); return used; }
static void close_field(u32 at) { AT(u16, out, at - 2) = (u16)(used - at); }
static void add(u16 id, const void *p, u32 n) { u32 at = open_field(id); put(p, n); close_field(at); }
static void report(u16 id) {
	u8 s[0x60];
	memset(s, 0, sizeof s);
	AT(u32, s, 0) = 0x00580198;
	AT(void *, s, 8) = miniport;
	AT(u32, s, 0x14) = 0x40050000 | id;
	AT(void *, s, 0x30) = out;
	AT(u32, s, 0x38) = used;
	NdisMIndicateStatusEx(miniport, s);
}
static const u8 *find(const u8 *p, u32 n, u16 id, u32 *length) {
	while (n >= 4) {
		u32 k = AT(u16, p, 2);
		CHECK(k + 4 <= n);
		if (AT(u16, p, 0) == id) { *length = k; return p + 4; }
		p += k + 4;
		n -= k + 4;
	}
	return 0;
}
// Timestamp, interval, capabilities, name, rates, channel 6
static const u8 beacon[] = {0,0,0,0,0,0,0,0, 100,0, 1,0, 0,6,'w','d','i','s','i','m', 1,4,0x82,0x84,0x8b,0x96, 3,1,6};
// Protected neighbours, as many as a block of flats has
static const u8 rsn[] = {48,20, 1,0, 0,15,172,4, 1,0, 0,15,172,4, 1,0, 0,15,172,2, 0,0};
static const u8 sae[] = {48,20, 1,0, 0,15,172,4, 1,0, 0,15,172,4, 1,0, 0,15,172,8, 0xc0,0};
static void networks(void) {
	u32 signal[2] = {(u32)-50, 90}, channel[2] = {6, 1};
	for (u32 i = 0; i <= 32; i++) {
		u8 id[6], b[sizeof beacon + sizeof rsn];
		memcpy(id, ap, 6);
		memcpy(b, beacon, sizeof beacon);
		memcpy(b + sizeof beacon, i == 2 ? sae : rsn, sizeof rsn);
		if (i) {
			id[4] = (u8)i;
			b[10] = 0x11;
			b[18] = (u8)('a' + i / 10);
			b[19] = (u8)('0' + i % 10);
			signal[0] = (u32)-60 - i;
		}
		begin(PORT);
		u32 at = open_field(8);
		add(2, id, 6);
		add(10, b, sizeof beacon + (i ? sizeof rsn : 0));
		add(11, signal, 8);
		add(0x3a, channel, 8);
		close_field(at);
		report(62);
	}
}
static u32 capabilities(u8 *answer) {
	u8 v[55];
	begin(0xffff);
	u32 at = open_field(0x21);
	memset(v, 0, sizeof v);
	AT(u32, v, 0) = 1500;
	AT(u16, v, 8) = 24;      // room in front of a frame
	memcpy(v + 10, own, 6);
	v[51] = 1;               // WPA3
	add(0x0f, v, sizeof v);
	close_field(at);
	at = open_field(0x22);
	memset(v, 0, sizeof v);
	v[34] = 1;               // protected management frames
	add(0x11, v, 45);
	close_field(at);
	at = open_field(0xb8);
	memset(v, 0, 18);
	v[4] = 4;                // peers
	v[5] = 1;                // the driver keeps the queues
	AT(u16, v, 6) = 4;
	add(0xb9, v, 18);
	close_field(at);
	memcpy(answer, out, used);
	return used;
}
// As a driver builds it: replay counters, and an empty list of key identifiers
static const u8 element[] = {48,22, 1,0, 0,15,172,4, 1,0, 0,15,172,4, 1,0, 0,15,172,2, 0x3c,0, 0,0};
static int secure;
static u32 filter; // what the system wants to receive
static u16 exempt; // type of the frames that may arrive in the clear, as on air
static void deliver(const u8 *frame, u32 n);
static void exchange(void) {
	// With a class of service, and the body aligned to four bytes
	u8 f[135], *e = f + 28;
	memset(f, 0, sizeof f);
	f[0] = 0x88; f[1] = 2;
	memcpy(f + 4, own, 6);
	memcpy(f + 10, ap, 6);
	f[14] = 1;
	memcpy(f + 16, f + 10, 6);
	e[0] = e[1] = 0xaa; e[2] = 3; e[6] = 0x88; e[7] = 0x8e;
	e[8] = 2; e[9] = 3; e[11] = 95; e[12] = 2; e[14] = 0x8a; e[16] = 16;
	e[24] = 1;                     // replay counter
	memset(e + 25, 0x5a, 32);      // number of the access point
	if (exempt == AT(u16, e, 6)) deliver(f, sizeof f);
}
static void connected(void) {
	u8 v[64];
	typedef void (*peer_t)(void *, u16, u16, const u8 *);
	u8 id[6];
	memcpy(id, ap, 6);
	if (secure) id[4] = 1;
	AT(peer_t, api, 4 + 12 * 8)(path, PORT, PEER, id);
	begin(PORT);
	u32 at = open_field(0x35);
	add(2, id, 6);
	memset(v, 0, sizeof v);
	AT(u32, v, 9) = secure ? 7 : 1;
	add(0x2d, v, 48);
	// Capabilities and interval, name, rates, security
	static const u8 fixed[] = {0x11, 0x15, 0xfa, 0, 0, 6, 'w','d','i','s','a','1', 1, 1, 0x82};
	memcpy(v, fixed, sizeof fixed);
	memcpy(v + sizeof fixed, element, sizeof element);
	add(0x2e, v, secure ? sizeof fixed + sizeof element : 4);
	close_field(at);
	report(76);
	begin(PORT);
	report(64);
	stage = 5;
	if (secure) exchange();
}
// Ask for the first frame of the exchange, or report how it ended.
static void ask(u32 kind, u32 status) {
	u8 id[6];
	memcpy(id, ap, 6);
	id[4] = 2;
	begin(PORT);
	add(2, id, 6);
	add(0x14b, &kind, 4);
	if (status) add(0x14c, &status, 4);
	report(134);
}
static int direct;
static u32 request(void *adapter, u8 *r) {
	u32 oid = AT(u32, r, 0x20), n = AT(u32, r, 0x30), k;
	u8 *b = AT(u8 *, r, 0x28);
	CHECK(adapter == &stage && r[0] == 0x96 && AT(u32, r, 4) == 12 && (oid >> 16) == 0xe440 && n >= 16);
	CHECK(AT(u32, r, 0x34) >= 2048);
	const u8 *f = b + 16;
	n -= 16;
	u32 answer = 16, m;
	switch (oid & 0xffff) {
	case 37: CHECK(stage == 2 && path); answer = capabilities(b); break;
	case 85: CHECK(path && find(f, n, 0xd8, &k) && k % 3 == 0); break;
	case 12:
		CHECK(stage == 3 && find(f, n, 0x28, &k) && k == 6 && *find(f, n, 0x28, &k) == 1);
		begin(PORT);
		{ u8 v[8]; memcpy(v, own, 6); v[6] = PORT; v[7] = 0; add(0x29, v, 8); }
		report(68);
		stage = 4;
		break;
	case 4:
		CHECK(stage >= 4 && AT(u16, b, 0) == PORT);
		CHECK(find(f, n, 2, &k) && k == 6 && find(f, n, 7, &k) && k == 12);
		// One pass. Zero stands for a scan without end.
		{ const u8 *mode = find(f, n, 6, &k); CHECK(mode && k == 10 && mode[0] == 1); }
		networks();
		begin(PORT);
		report(60);
		break;
	case 6: {
		const u8 *p = find(f, n, 0x33, &k), *t;
		u32 m = k;
		CHECK(p && find(p, m, 0x3f, &k) && k == 14);
		CHECK((t = find(p, m, 0x3b, &k)) && k == 6 && t[0] == 'w');
		CHECK((t = find(p, m, 0x3c, &k)) && k == 4 && (*t == 1 || *t == 7 || *t == 9));
		secure = *t == 7;
		u32 modern = *t == 9;
		CHECK(find(p, m, 0x3f, &k)[3] == modern); // protected management frames
		CHECK(find(p, m, 0x3d, &k) && find(p, m, 0x3e, &k));
		p = find(f, n, 0x34, &m);
		CHECK(p && (t = find(p, m, 2, &k)) && k == 6 && t[5] == 2 && find(p, m, 10, &k) && k == sizeof beacon + (secure || modern ? sizeof rsn : 0));
		if (modern) { ask(0, 0); break; }
		connected();
		break;
	}
	case 8: {
		u32 status;
		typedef void (*gone_t)(void *, u16, u16, u32 *);
		CHECK(find(f, n, 0x36, &k) && k == 8);
		if (stage == 5) AT(gone_t, api, 4 + 13 * 8)(path, PORT, PEER, &status);
		stage = 4;
		begin(PORT);
		report(21);
		break;
	}
	case 36: {
		const u8 *t = find(f, n, 0x47, &k);
		CHECK(t && k == 4);
		filter = AT(u32, t, 0);
		CHECK(!(filter & 0x20)); // nobody may listen to foreign traffic
		break;
	}
	case 28: {
#ifdef SLOW_RADIO // refuses settings until the radio is on, as MediaTek's drivers do
		static int on;
#ifdef NEVER_JOINS // finds networks and joins none
		on = 0;
#endif
		if (!on) { on = 1; begin(0xffff); report(22); return 0xc0000001; }
#endif
		const u8 *t = find(f, n, 0x48, &k);
		CHECK(t && k == 10 && AT(u32, t, 2) == 2 && AT(u32, t, 6) == 1);
		exempt = AT(u16, t, 0);
		break;
	}
	case 135: {
		const u8 *t = find(f, n, 0x14f, &k), *c = find(f, n, 0x150, &m);
		CHECK(direct && t && k == 4 && AT(u32, t, 0) == 0 && c);
		CHECK((t = find(f, n, 2, &k)) && k == 6 && t[4] == 2);
		CHECK((t = find(c, m, 0x152, &k)) && k == 2 && AT(u16, t, 0) == 19);
		CHECK(find(c, m, 0x153, &k) && k == 32 && find(c, m, 0x154, &k) && k == 64);
		CHECK(!find(c, m, 0x155, &k));
		ask(3, 35);
		break;
	}
	case 11: case 30: break;
	default: CHECK(0);
	}
	AT(u32, b, 4) = 0;
	AT(u32, r, 0x3c) = answer;
	// Every second answer comes later, as real drivers do it.
	static int late;
	if (++late & 1) return 0;
	NdisMOidRequestComplete(miniport, r, 0);
	return 0x103;
}
static u32 urgent(void *adapter, u8 *r) {
	direct = 1;
	u32 status = request(adapter, r);
	direct = 0;
	return status;
}

// ---- packets -------------------------------------------------------------------
static u32 described;
static void describe(void *c, u8 *list, u32 *status) {
	u8 *m = AT(u8 *, list, 0x60);
	CHECK(c == &path && m && AT(u8 *, m, 0x10) == list && AT(u16, m, 0x20) == PORT && AT(u16, m, 0x22) == PEER);
	// The driver's own room behind the system's part
	for (int i = 0; i < 40; i++) CHECK(m[0x60 + i] == 0);
	memset(m + 0x60, 0xaa, 40);
	described++;
	*status = 0;
}
static void undescribe(void *c, u8 *list) { CHECK(described-- > 0); }
// Descriptor in the first 0x40 bytes of a block, data behind the list
static void bounce(const u8 *frame, u32 n) {
	if (tail - head == 64) return;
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
	data[1] = 2;                          // from the access point
	memcpy(data + 4, frame + 10, 6);      // to the sender
	memcpy(data + 10, frame + 4, 6);
	memcpy(data + 16, frame + 16, 6);     // from its target
	if (data[16] & 1) memcpy(data + 16, ap, 6);
	waiting[tail++ % 64] = l;
}
static void deliver(const u8 *frame, u32 n) {
	typedef void (*receive_t)(void *, u32, u16, u8, void *, u32 *);
	u8 copy[160];
	u32 status = 1;
	if (!(filter & 1)) return; // as real cards do
	CHECK((filter & 8) && (filter & 6));
	// bounce() turns the direction round
	memcpy(copy, frame, n);
	memcpy(copy + 4, frame + 10, 6);
	memcpy(copy + 10, frame + 4, 6);
	bounce(copy, n);
	AT(receive_t, api, 4 + 9 * 8)(path, 0, PEER, 16, 0, &status);
	CHECK(status == 0);
}
// Transfer lists start with the descriptor, in front of the room for headers.
IN u32 NdisMRegisterScatterGatherDma(void *, void *, void **);
IN u32 NdisMAllocateNetBufferSGList(void *, void *, void *, u32, void *, u32);
IN void NdisMFreeNetBufferSGList(void *, void *, void *);
static void *dma;
static u32 listed;
static void transfer(void *object, void *reserved, u8 *list, u8 *b) {
	u8 *d = AT(u8 *, b, 8);
	u32 bytes = 0;
	for (u32 i = 0; i < AT(u32, list, 0); i++) bytes += AT(u32, list, 24 + i * 24);
	CHECK((AT(u64, list, 16) & 4095) == (AT(u64, d, 0x18) & 4095));
	CHECK(bytes == AT(u32, b, 0x10) + AT(u32, b, 0x18));
	listed++;
	NdisMFreeNetBufferSGList(dma, list, b);
}
static void send(void *c, u16 port, u16 peer, u8 class, u16 queued, u32 active, u8 robust) {
	typedef void (*dequeue_t)(void *, u32, u8, u16, u8 **);
	typedef void (*done_t)(void *, u32, u8 *);
	typedef void (*receive_t)(void *, u32, u16, u8, void *, u32 *);
	CHECK(c == &path && port == PORT && peer == PEER && queued);
	u8 *list = 0;
	AT(dequeue_t, api, 4)(path, ~0u, 0xff, 8, &list);
	for (u8 *l = list; l; l = AT(u8 *, l, 0)) {
		u8 *b = AT(u8 *, l, 8), *d = AT(u8 *, b, 0x20);
		u32 at = AT(u32, b, 0x28), n = AT(u32, b, 0x18);
		const u8 *f = AT(u8 *, d, 0x18) + at;
		u32 before = listed;
		CHECK(NdisMAllocateNetBufferSGList(dma, b, b, 1, 0, 0) == 0 && listed == before + 1);
		CHECK(at == 24 && n >= 32 && f[0] == 8 && f[1] == 1 && f[4] == ap[0] && f[9] == ap[5] && f[15] == own[5]);
		CHECK(f[24] == 0xaa && AT(u16, AT(u8 *, l, 0x60), 0x28) == (f[30] << 8 | f[31]));
		if (secure) {
			const u8 *key = f + 32;
			CHECK(n == 32 + 4 + 95 + sizeof element && f[30] == 0x88 && f[31] == 0x8e && key[1] == 3);
			CHECK(key[4 + 94] == sizeof element);
			for (u32 i = 0; i < sizeof element; i++) CHECK(key[4 + 95 + i] == element[i]);
			u8 v[10];
			memcpy(v, f + 4, 6);
			AT(u32, v, 6) = 0x1234;
			begin(PORT);
			add(0x31, v, 10);
			report(51);
			continue;
		}
		bounce(f, n);
	}
	if (list) AT(done_t, api, 12)(path, 0, list);
	u32 status = 1;
	if (head != tail) {
		AT(receive_t, api, 4 + 9 * 8)(path, 0, PEER, 16, 0, &status);
		CHECK(status == 0 && head == tail && lent == 0);
	}
}
static void fetch(void *c, u16 peer, u8 class, u8 **list) {
	u8 *last = 0;
	*list = 0;
	for (; head != tail; head++, lent++) {
		u8 *l = waiting[head % 64];
		if (last) AT(u8 *, last, 0) = l; else *list = l;
		last = l;
	}
}
IN void NdisFreeMemory(void *, u32, u32);
static void give_back(void *c, u8 *list) {
	while (list) {
		u8 *next = AT(u8 *, list, 0);
		NdisFreeMemory(list, 0, 0);
		lent--;
		list = next;
	}
}
static u32 start_path(void *c, u8 *config, u16 *limit) {
	CHECK(c == &path && config[0x18] == 1 && config[0x19] == 4 && config[4] == 1);
	*limit = 32;
	return 0;
}
static void add_port(void *c, u16 port, u32 mode) { CHECK(port == PORT && mode == 1); }
static void configure_peer(void *c, u16 port, u16 peer, u32 *config) { CHECK(peer == PEER && *config <= 2); }
static void nothing(void) {}

// ---- adapter ----------------------------------------------------------------------
static u32 allocate(void *handle, void *context, void *init, u8 *wdi, u8 *attributes) {
	CHECK(stage == 0 && context == &miniport && init && wdi[0] == 0xc3 && AT(u32, wdi, 4) >= 0x10108);
	miniport = handle;
	opened = AT(opened_t, wdi, 8);
	AT(void *, attributes, 8) = &stage;
	stage = 1;
	return 0;
}
static u32 open(void *a, void *init) {
	CHECK(a == &stage && stage == 1);
	stage = 2;
	opened(miniport, 0);
	return 0x103;
}
static u32 connect_path(void *a, void *handle, u8 *functions, void **context, u8 *handlers, u32 *extra) {
	CHECK(a == &stage && stage == 2 && functions[0] == 0xc2 && handlers[0] == 0xc1 && AT(u16, handlers, 2) == 0xcc);
	path = handle;
	memcpy(api, functions, sizeof api);
	*context = &path;
	*extra = 40;
	for (int i = 0; i < 25; i++) AT(void *, handlers, 4 + i * 8) = nothing;
	AT(void *, handlers, 4 + 1 * 8) = describe;
	AT(void *, handlers, 4 + 2 * 8) = undescribe;
	AT(void *, handlers, 4 + 3 * 8) = send;
	AT(void *, handlers, 4 + 11 * 8) = fetch;
	AT(void *, handlers, 4 + 12 * 8) = give_back;
	AT(void *, handlers, 4 + 16 * 8) = start_path;
	AT(void *, handlers, 4 + 18 * 8) = add_port;
	AT(void *, handlers, 4 + 22 * 8) = configure_peer;
	return 0;
}
// A timer gets the context it was created with, unless setting it names another.
IN u32 NdisAllocateTimerObject(void *, void *, void **);
IN u8 NdisSetTimerObject(void *, long long, u32, void *);
static void *timer;
static u32 rounds;
static void tick(void *a, void *context, void *b, void *c) {
	CHECK(context == (rounds ? (void *)&timer : (void *)&rounds));
	if (!rounds++) NdisSetTimerObject(timer, -20000, 0, &timer);
}
static u32 start(void *a) {
	CHECK(stage == 2 && path); stage = 3;
	static struct { u8 type, revision; u16 size; u32 tag; void *run, *context; } about = {0x97, 1, 24, 0x74736574, 0, &rounds};
	about.run = tick;
	static u8 transfers[0x28];
	AT(u32, transfers, 0) = 0x00280183;
	AT(u32, transfers, 8) = 4096;
	AT(void *, transfers, 0x10) = transfer;
	CHECK(NdisMRegisterScatterGatherDma(miniport, transfers, &dma) == 0 && dma);
	CHECK(NdisAllocateTimerObject(miniport, &about, &timer) == 0);
	NdisSetTimerObject(timer, -20000, 0, 0);
	return 0;
}
u32 DriverEntry(void *driver, void *registry) {
	static u8 mini[0x98], wifi[0x70];
	static void *handle;
	AT(u32, mini, 0) = 0x0098028a;
	mini[4] = 6;
	mini[5] = 50;
	AT(void *, mini, 0x40) = request;
	AT(void *, mini, 0x88) = urgent;
	AT(u32, wifi, 0) = 0x007001c0;
	AT(u32, wifi, 4) = 0x1010c;
	AT(void *, wifi, 0x08) = allocate;
	AT(void *, wifi, 0x10) = nothing;
	AT(void *, wifi, 0x18) = open;
	AT(void *, wifi, 0x20) = nothing;
	AT(void *, wifi, 0x28) = start;
	AT(void *, wifi, 0x50) = connect_path;
	return NdisMRegisterWdiMiniportDriver(driver, registry, &miniport, mini, wifi, &handle);
}
