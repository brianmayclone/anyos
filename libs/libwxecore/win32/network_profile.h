// SPDX-License-Identifier: MIT
// anyOS currently reports a single configured non-loopback adapter.
typedef struct { Object base; u16 name[17]; } PreferredNetwork;
static u32 __stdcall network_preferred(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    u16 name[17] = {0};
    u32 state[4], err = wxe_network_state(state, name);
    if (err) return 0x80070000u | err;
    if (!state[2] || !state[0] || !state[1] || !name[0]) return 0;
    PreferredNetwork *p = malloc(sizeof *p);
    if (!p) return NOMEM;
    p->base = (Object){methods(NETWORK_PROFILE), 1, NETWORK_PROFILE, NULL, NULL};
    for (unsigned i = 0; i < 17; i++) p->name[i] = name[i];
    *out = p;
    return 0;
}
static u32 __stdcall network_label(PreferredNetwork *p, void **out) {
    if (!out) return POINTER;
    u32 n = 0;
    while (p->name[n]) ++n;
    return WindowsCreateString(p->name, n, out);
}
static u32 __stdcall network_level(PreferredNetwork *p, u32 *out) {
    if (!out) return POINTER;
    *out = 0; // None
    u16 name[17] = {0};
    u32 state[4], err = wxe_network_state(state, name);
    if (err) return 0x80070000u | err;
    for (unsigned i = 0; i < 17; ++i)
        if (p->name[i] != name[i]) return 0;
    if (state[2] && state[0]) *out = 1; // LocalAccess, no reachability probe
    return 0;
}
static u32 __stdcall network_usage(Object *o, int64_t start, int64_t end, void **out) {
    (void)start; (void)end;
    return unavailable(o, out);
}
static u32 __stdcall network_roaming(Object *o, int64_t start, int64_t end, u32 flags, void **out) {
    (void)flags;
    return network_usage(o, start, end, out);
}
static u32 __stdcall network_sort(Object *o, void *pairs, u32 options, void **out) {
    (void)pairs; (void)options;
    return unavailable(o, out);
}
// As in INetworkCostManager: a wired adapter without a tariff. The type is
// unknown while the network is down.
static u32 __stdcall network_cost(PreferredNetwork *p, void **out) {
    (void)p;
    if (!out) return POINTER;
    *out = NULL;
    return make(CONNECTION_COST, NULL, NULL, out);
}
static u32 __stdcall cost_type(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = 0;
    u16 name[17] = {0};
    u32 state[4], err = wxe_network_state(state, name);
    if (err) return 0x80070000u | err;
    *out = state[2] && state[0] ? 1 : 0; // Unrestricted, Unknown
    return 0;
}
static u32 __stdcall cost_flag(Object *o, u8 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = 0;
    return 0;
}
// IConnectionProfile2. Every adapter is presented as Ethernet, like in
// GetIfEntry2: neither a cellular nor a Wi-Fi connection (cost_flag), so
// there are no details, no provider and no signal, and no domain.
static u32 __stdcall network_none(Object *o, void **out) {
    (void)o;
    if (!out) return POINTER;
    *out = NULL;
    return 0;
}
static u32 __stdcall network_domain(Object *o, u32 *out) {
    (void)o;
    if (!out) return POINTER;
    *out = 0; // None
    return 0;
}
static u32 __stdcall network_history(Object *o, int64_t start, int64_t end, u32 step, uint64_t states, void **out) {
    (void)step; (void)states;
    return network_usage(o, start, end, out);
}
static u32 __stdcall network_intervals(Object *o, int64_t start, int64_t end, uint64_t states, void **out) {
    (void)states;
    return network_usage(o, start, end, out);
}
