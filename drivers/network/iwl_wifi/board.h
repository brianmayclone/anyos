// SPDX-License-Identifier: MIT
// Intel WRDS revisions 0..2 and WGDS revisions 0..3. ACPI package layout
// per iwlwifi fw/acpi.h. EWRD holds alternatives to the WRDS profile that
// only a platform proximity event selects. PPAG raises antenna gain and
// WTAS relaxes the static limit, so leaving both unused never exceeds WRDS.
// Boot requests only the preflighted PCI function by its path of _ADR
// values below the host bridge. A plug-in card sits below its root port,
// where the platform attaches the tables to the slot device. Reuse the
// existing AML worker and copy scalar values before it drops the namespace.
/* Two chains of 11 sub-bands, state, eight profiles of three bands. */
#define QUZ_CHAINS 22
#define QUZ_REGIONS 72
#define QUZ_BOARD_BYTES (QUZ_CHAINS + 1 + QUZ_REGIONS)
#define QUZ_PATH 4
static struct {
    uacpi_u32 path[QUZ_PATH];
    uacpi_size depth;
    // Each regional band has maximum power, chain A and chain B offset.
    // Values the platform does not list stay zero as in the reference.
    uacpi_u8 limits[QUZ_BOARD_BYTES], requested, published;
} quz_board;

static uacpi_bool quz_path_matches(const uacpi_u32 *path, uacpi_size depth)
{
    if (!path || !depth || depth != quz_board.depth) return UACPI_FALSE;
    for (uacpi_size i = 0; i < depth; ++i)
        if (path[i] != quz_board.path[i]) return UACPI_FALSE;
    return UACPI_TRUE;
}

void anyos_quz_request(const uacpi_u32 *path, uacpi_size depth)
{
    if (!path || !depth || depth > QUZ_PATH || quz_board.requested) return;
    for (uacpi_size i = 0; i < depth; ++i) quz_board.path[i] = path[i];
    quz_board.depth = depth;
    quz_board.requested = 1;
}

// 0 = unavailable, 1 = malformed, 3 = static per-chain profile, 4 = the
// platform sets no limit and the radio keeps its own NVM limits.
// Never use a partial profile.
uacpi_u8 anyos_quz_limits(const uacpi_u32 *path, uacpi_size depth, uacpi_u8 *out, uacpi_size n)
{
    uacpi_u8 status = __atomic_load_n(&quz_board.published, __ATOMIC_ACQUIRE);
    if (!status || !out || n != QUZ_BOARD_BYTES || !quz_path_matches(path, depth)) return 0;
    if (status == 3)
        for (unsigned i = 0; i < QUZ_BOARD_BYTES; ++i) out[i] = quz_board.limits[i];
    return status;
}

static uacpi_bool quz_integer(uacpi_object_array a, unsigned i, uacpi_u64 *v)
{
    return a.objects && i < a.count && a.objects[i] &&
        uacpi_object_get_integer(a.objects[i], v) == UACPI_STATUS_OK;
}

// 0 = malformed, 1 = enabled profile stored, 2 = absent or disabled.
static uacpi_u8 quz_parse_wrds(uacpi_object *obj)
{
    uacpi_object_array outer;
    uacpi_u64 rev;
    if (!obj || uacpi_object_get_package(obj, &outer) != UACPI_STATUS_OK ||
        outer.count < 2 || outer.count > 16 || !quz_integer(outer, 0, &rev) || rev > 2)
        return 0;
    const unsigned counts[] = {12, 24, 46};
    unsigned bands = rev ? 11 : 5;
    uacpi_bool found = UACPI_FALSE, enabled = UACPI_FALSE;
    for (unsigned i = 1; i < outer.count; ++i) {
        uacpi_object_array p;
        uacpi_u64 v;
        if (!outer.objects[i] || uacpi_object_get_package(outer.objects[i], &p) != UACPI_STATUS_OK ||
            !quz_integer(p, 0, &v)) return 0;
        if (v != 7) continue; // ACPI Wi-Fi domain
        if (found || p.count != counts[rev] || !quz_integer(p, 1, &v))
            return 0;
        found = UACPI_TRUE;
        enabled = v & 1;
        for (unsigned j = 0; j < p.count - 2; ++j) {
            if (!quz_integer(p, j + 2, &v) || v > 255) return 0;
            // Concurrent dual-band chains three and four are not used.
            if (j / bands < 2)
                quz_board.limits[11 * (j / bands) + j % bands] = (uacpi_u8)v;
        }
    }
    return found && enabled ? 1 : 2;
}

// Regional offsets. An unknown or malformed table is ignored as a whole,
// which matches the reference driver and leaves the WRDS limits in force.
static uacpi_bool quz_parse_wgds(uacpi_object *obj)
{
    uacpi_object_array outer;
    uacpi_u64 rev;
    uacpi_u8 table[QUZ_REGIONS] = {0};
    if (!obj || uacpi_object_get_package(obj, &outer) != UACPI_STATUS_OK ||
        outer.count < 2 || outer.count > 16 || !quz_integer(outer, 0, &rev) || rev > 3)
        return UACPI_FALSE;
    for (unsigned i = 1; i < outer.count; ++i) {
        uacpi_object_array p;
        uacpi_u64 v, profiles = 3;
        if (!outer.objects[i] || uacpi_object_get_package(outer.objects[i], &p) != UACPI_STATUS_OK ||
            !quz_integer(p, 0, &v)) return UACPI_FALSE;
        if (v != 7) continue;
        unsigned at = 1, bands = rev >= 2 ? 3 : 2;
        if (rev == 3 && (!quz_integer(p, at++, &profiles) || profiles < 3 || profiles > 8))
            return UACPI_FALSE;
        if (p.count != at + profiles * bands * 3) return UACPI_FALSE;
        for (unsigned n = 0; n < profiles * bands * 3; ++n) {
            if (!quz_integer(p, at + n, &v) || v > 255) return UACPI_FALSE;
            unsigned band = n / 3 % bands, at = n / (3 * bands) * 9 + n % 3;
            table[at + band * 3] = (uacpi_u8)v;
            // Older tables have no 6 GHz band, which then follows 5 GHz.
            if (bands == 2 && band == 1) table[at + 6] = (uacpi_u8)v;
        }
        // Revision 1 selects the South Korea variant of the offsets.
        quz_board.limits[QUZ_CHAINS] = rev == 1 ? 2 : 1;
        for (unsigned n = 0; n < sizeof table; ++n) quz_board.limits[QUZ_CHAINS + 1 + n] = table[n];
        return UACPI_TRUE;
    }
    return UACPI_FALSE;
}


struct quz_match { uacpi_namespace_node *node; uacpi_bool duplicate; };

static uacpi_iteration_decision quz_candidate(void *ctx, uacpi_namespace_node *node, uacpi_u32 depth)
{
    (void)depth;
    struct quz_match *match = ctx;
    static const char *ids[] = {"PNP0A08", "PNP0A03", UACPI_NULL};
    uacpi_namespace_node *bridge = node, *method;
    if (uacpi_namespace_node_find(node, "WRDS", &method) != UACPI_STATUS_OK)
        return UACPI_ITERATION_DECISION_CONTINUE;
    for (uacpi_size i = quz_board.depth; i--; bridge = uacpi_namespace_node_parent(bridge)) {
        uacpi_u64 adr;
        if (!bridge || uacpi_eval_adr(bridge, &adr) != UACPI_STATUS_OK ||
            adr != quz_board.path[i]) return UACPI_ITERATION_DECISION_CONTINUE;
    }
    if (bridge && uacpi_device_matches_pnp_id(bridge, ids) &&
        optional_zero(bridge, "_BBN") && optional_zero(bridge, "_SEG")) {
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
        UACPI_NULL, UACPI_OBJECT_DEVICE_BIT, 32, &match) == UACPI_STATUS_OK && !match.duplicate) {
        if (!match.node) {
            result = 4;
        } else if (usable(match.node) &&
            uacpi_eval_simple_package(match.node, "WRDS", &obj) == UACPI_STATUS_OK) {
            switch (quz_parse_wrds(obj)) {
            case 1: result = 3; break;
            case 2: result = 4; break;
            default: break;
            }
        }
    }
    if (obj) uacpi_object_unref(obj);
    obj = UACPI_NULL;
    if (result == 3 &&
        uacpi_eval_simple_package(match.node, "WGDS", &obj) == UACPI_STATUS_OK)
        quz_parse_wgds(obj);
    if (obj) uacpi_object_unref(obj);
    __atomic_store_n(&quz_board.published, result, __ATOMIC_RELEASE);
}
