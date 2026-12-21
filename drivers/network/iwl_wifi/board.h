// SPDX-License-Identifier: MIT
// Intel WRDS revisions 0..2. ACPI package layout per iwlwifi fw/acpi.h.
// Boot requests only the preflighted integrated PCI function. Reuse the
// existing AML worker and copy scalar values before it drops the namespace.
static struct {
    uacpi_u32 address;
    uacpi_u8 limits[10], requested, published;
} quz_board;

void anyos_quz_request(uacpi_u8 slot, uacpi_u8 function)
{
    if (slot >= 32 || function >= 8 || quz_board.requested) return;
    quz_board.address = ((uacpi_u32)slot << 16) | function;
    quz_board.requested = 1;
}

// 0 = unavailable, 1 = invalid/disabled, 2 = additional policy needed,
// 3 = static per-chain profile. Never use a partial or default profile.
uacpi_u8 anyos_quz_limits(uacpi_u8 slot, uacpi_u8 function, uacpi_u8 *out, uacpi_size n)
{
    uacpi_u8 status = __atomic_load_n(&quz_board.published, __ATOMIC_ACQUIRE);
    if (!status || !out || n != 10 || slot >= 32 || function >= 8 ||
        quz_board.address != (((uacpi_u32)slot << 16) | function)) return 0;
    if (status == 3)
        for (unsigned i = 0; i < 10; ++i) out[i] = quz_board.limits[i];
    return status;
}

static uacpi_bool quz_integer(uacpi_object_array a, unsigned i, uacpi_u64 *v)
{
    return a.objects && i < a.count && a.objects[i] &&
        uacpi_object_get_integer(a.objects[i], v) == UACPI_STATUS_OK;
}

static uacpi_bool quz_parse_wrds(uacpi_object *obj)
{
    uacpi_object_array outer;
    uacpi_u64 rev;
    if (!obj || uacpi_object_get_package(obj, &outer) != UACPI_STATUS_OK ||
        outer.count < 2 || outer.count > 16 || !quz_integer(outer, 0, &rev) || rev > 2)
        return UACPI_FALSE;
    const unsigned counts[] = {12, 24, 46};
    unsigned bands = rev ? 11 : 5;
    uacpi_bool found = UACPI_FALSE;
    for (unsigned i = 1; i < outer.count; ++i) {
        uacpi_object_array p;
        uacpi_u64 v;
        if (!outer.objects[i] || uacpi_object_get_package(outer.objects[i], &p) != UACPI_STATUS_OK ||
            !quz_integer(p, 0, &v)) return UACPI_FALSE;
        if (v != 7) continue; // ACPI Wi-Fi domain
        if (found || p.count != counts[rev] || !quz_integer(p, 1, &v) || v != 1)
            return UACPI_FALSE;
        found = UACPI_TRUE;
        for (unsigned j = 0; j < p.count - 2; ++j) {
            if (!quz_integer(p, j + 2, &v) || v > 255) return UACPI_FALSE;
            // REDUCE_TX_POWER v5 carries two chains, five sub-bands each.
            if (j / bands < 2 && j % bands < 5)
                quz_board.limits[5 * (j / bands) + j % bands] = (uacpi_u8)v;
        }
    }
    return found;
}

struct quz_match { uacpi_namespace_node *node; uacpi_bool duplicate; };

static uacpi_iteration_decision quz_candidate(void *ctx, uacpi_namespace_node *node, uacpi_u32 depth)
{
    (void)depth;
    struct quz_match *match = ctx;
    static const char *ids[] = {"PNP0A08", "PNP0A03", UACPI_NULL};
    uacpi_namespace_node *bridge, *method;
    uacpi_u64 adr;
    if (uacpi_namespace_node_find(node, "WRDS", &method) == UACPI_STATUS_OK &&
        (bridge = uacpi_namespace_node_parent(node)) &&
        uacpi_device_matches_pnp_id(bridge, ids) &&
        optional_zero(bridge, "_BBN") && optional_zero(bridge, "_SEG") &&
        uacpi_eval_adr(node, &adr) == UACPI_STATUS_OK && adr == quz_board.address) {
        if (match->node) match->duplicate = UACPI_TRUE;
        match->node = node;
    }
    return UACPI_ITERATION_DECISION_CONTINUE;
}

static void quz_collect(void)
{
    if (!quz_board.requested || __atomic_load_n(&quz_board.published, __ATOMIC_RELAXED)) return;
    struct quz_match match = {0};
    uacpi_u8 result = 1;
    uacpi_object *obj = UACPI_NULL;
    if (uacpi_namespace_for_each_child(uacpi_namespace_root(), quz_candidate,
        UACPI_NULL, UACPI_OBJECT_DEVICE_BIT, 32, &match) == UACPI_STATUS_OK &&
        match.node && !match.duplicate && usable(match.node) &&
        uacpi_eval_simple_package(match.node, "WRDS", &obj) == UACPI_STATUS_OK &&
        quz_parse_wrds(obj)) {
        static const char *const extras[] = {"EWRD", "WGDS", "PPAG", "WTAS"};
        result = 3;
        for (unsigned i = 0; i < 4; ++i) {
            uacpi_namespace_node *extra;
            if (uacpi_namespace_node_find(match.node, extras[i], &extra) != UACPI_STATUS_NOT_FOUND)
                result = 2;
        }
    }
    if (obj) uacpi_object_unref(obj);
    __atomic_store_n(&quz_board.published, result, __ATOMIC_RELEASE);
}
