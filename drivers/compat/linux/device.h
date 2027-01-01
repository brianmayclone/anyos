/* SPDX-License-Identifier: MIT
 * Packet buffers, PCI functions, DMA, interrupts and firmware files. */
#pragma once
#include "base.h"

/* ---- packet buffers: linear, one owner ---- */
struct sk_buff {
	struct sk_buff *next, *prev;
	struct net_device *dev;
	u8 *head, *data, *tail, *end;
	u32 len, truesize;
	u32 priority;
	u16 queue_mapping, mac_header, network_header, transport_header;
	__be16 protocol;
	u8 pkt_type, ip_summed, encapsulation;
	u32 cookie; /* nonzero when the system waits for the result */
	u8 cb[80] __aligned(8);
};
struct sk_buff_head { struct sk_buff *next, *prev; u32 qlen; spinlock_t lock; };
#define NET_SKB_PAD 128
#define CHECKSUM_NONE 0
struct sk_buff *lx_skb_alloc(u32 size, u32 headroom);
void lx_skb_free(struct sk_buff *);
#define dev_alloc_skb(n) lx_skb_alloc(n, NET_SKB_PAD)
#define netdev_alloc_skb(d, n) lx_skb_alloc(n, NET_SKB_PAD)
#define alloc_skb(n, g) lx_skb_alloc(n, 0)
#define dev_kfree_skb_any(s) lx_skb_free(s)
#define dev_kfree_skb_irq(s) lx_skb_free(s)
#define dev_kfree_skb(s) lx_skb_free(s)
#define kfree_skb(s) lx_skb_free(s)
#define consume_skb(s) lx_skb_free(s)
static inline u32 skb_headroom(const struct sk_buff *s) { return s->data - s->head; }
static inline u32 skb_tailroom(const struct sk_buff *s) { return s->end - s->tail; }
static inline u8 *skb_tail_pointer(const struct sk_buff *s) { return s->tail; }
static inline void skb_reserve(struct sk_buff *s, u32 n) { s->data += n; s->tail += n; }
void lx_skb_bounds(const char *what);
static inline void *skb_put(struct sk_buff *s, u32 n)
{
	void *p = s->tail;
	if (n > skb_tailroom(s))
		lx_skb_bounds("put");
	s->tail += n; s->len += n;
	return p;
}
static inline void *skb_push(struct sk_buff *s, u32 n)
{
	if (n > skb_headroom(s))
		lx_skb_bounds("push");
	s->data -= n; s->len += n;
	return s->data;
}
static inline void *skb_pull(struct sk_buff *s, u32 n)
{
	if (n > s->len)
		return NULL;
	s->data += n; s->len -= n;
	return s->data;
}
static inline void skb_trim(struct sk_buff *s, u32 n) { if (n < s->len) { s->len = n; s->tail = s->data + n; } }
static inline void *skb_put_data(struct sk_buff *s, const void *d, u32 n) { return memcpy(skb_put(s, n), d, n); }
static inline void *skb_put_zero(struct sk_buff *s, u32 n) { return memset(skb_put(s, n), 0, n); }
static inline void skb_put_u8(struct sk_buff *s, u8 v) { *(u8 *)skb_put(s, 1) = v; }
static inline struct sk_buff *skb_copy(const struct sk_buff *s, gfp_t g)
{
	struct sk_buff *n = lx_skb_alloc(s->len, skb_headroom(s));
	if (n) { skb_put_data(n, s->data, s->len); memcpy(n->cb, s->cb, sizeof(n->cb)); n->priority = s->priority; n->protocol = s->protocol; n->queue_mapping = s->queue_mapping; }
	return n;
}
/* Buffers are allocated with their final room and cannot grow. */
#define pskb_expand_head(s, h, t, g) (((h) > 0 || (t) > 0) ? -ENOMEM : 0)
#define skb_reset_mac_header(s) ((s)->mac_header = (s)->data - (s)->head)
#define skb_network_header(s) ((s)->head + (s)->network_header)
#define skb_transport_header(s) ((s)->head + (s)->transport_header)
#define skb_get_queue_mapping(s) ((s)->queue_mapping)
#define skb_set_queue_mapping(s, q) ((s)->queue_mapping = (q))
#define skb_is_nonlinear(s) 0
#define skb_linearize(s) 0
static inline void skb_queue_head_init(struct sk_buff_head *q) { q->next = q->prev = (struct sk_buff *)q; q->qlen = 0; }
#define __skb_queue_head_init skb_queue_head_init
static inline u32 skb_queue_len(const struct sk_buff_head *q) { return q->qlen; }
#define skb_queue_empty(q) ((q)->qlen == 0)
static inline void lx_skb_insert(struct sk_buff *s, struct sk_buff *p, struct sk_buff *n, struct sk_buff_head *q)
{ s->next = n; s->prev = p; n->prev = s; p->next = s; q->qlen++; }
static inline void skb_queue_tail(struct sk_buff_head *q, struct sk_buff *s) { lx_skb_insert(s, q->prev, (struct sk_buff *)q, q); }
static inline void skb_queue_head(struct sk_buff_head *q, struct sk_buff *s) { lx_skb_insert(s, (struct sk_buff *)q, q->next, q); }
static inline void skb_unlink(struct sk_buff *s, struct sk_buff_head *q) { s->next->prev = s->prev; s->prev->next = s->next; s->next = s->prev = NULL; q->qlen--; }
static inline struct sk_buff *skb_peek(const struct sk_buff_head *q) { return q->qlen ? q->next : NULL; }
static inline struct sk_buff *skb_dequeue(struct sk_buff_head *q) { struct sk_buff *s = skb_peek(q); if (s) skb_unlink(s, q); return s; }
static inline void skb_queue_purge(struct sk_buff_head *q) { struct sk_buff *s; while ((s = skb_dequeue(q))) lx_skb_free(s); }
#define __skb_queue_tail skb_queue_tail
#define __skb_queue_head skb_queue_head
#define __skb_dequeue skb_dequeue
#define __skb_unlink skb_unlink
#define __skb_queue_purge skb_queue_purge
#define skb_queue_walk(q, s) for (s = (q)->next; s != (struct sk_buff *)(q); s = s->next)
#define skb_queue_walk_safe(q, s, t) for (s = (q)->next, t = s->next; s != (struct sk_buff *)(q); s = t, t = s->next)

/* ---- interrupt and poll plumbing ---- */
typedef int irqreturn_t;
#define IRQ_NONE 0
#define IRQ_HANDLED 1
#define IRQ_WAKE_THREAD 2
#define IRQF_SHARED 0
typedef irqreturn_t (*irq_handler_t)(int, void *);
#define NAPI_POLL_WEIGHT 64
struct net_device { int unused; };
struct napi_struct { int (*poll)(struct napi_struct *, int); bool scheduled, enabled; };
void lx_napi_add(struct napi_struct *, int (*)(struct napi_struct *, int));
void lx_napi_del(struct napi_struct *);
#define netif_napi_add(d, n, p) ((void)(d), lx_napi_add(n, p))
#define netif_napi_del(n) lx_napi_del(n)
#define napi_enable(n) ((void)((n)->enabled = true))
#define napi_disable(n) ((void)((n)->enabled = (n)->scheduled = false))
#define napi_schedule(n) ((void)((n)->scheduled = true))
#define napi_is_scheduled(n) ((n)->scheduled)
#define napi_synchronize(n) ((void)(n))
static inline bool napi_complete_done(struct napi_struct *n, int d) { n->scheduled = false; return true; }
#define napi_complete(n) napi_complete_done(n, 0)
#define alloc_netdev_dummy(x) ((struct net_device *)lx_alloc(sizeof(struct net_device)))
#define free_netdev(d) lx_free(d)
#define init_dummy_netdev(d) ((void)(d))
int lx_irq_request(irq_handler_t hard, irq_handler_t thread, void *arg);
void lx_irq_free(void *arg);
#define devm_request_threaded_irq(d, i, h, t, f, n, a) ((void)(d), lx_irq_request(h, t, a))
#define devm_free_irq(d, i, a) lx_irq_free(a)
#define request_irq(i, h, f, n, a) lx_irq_request(h, NULL, a)
#define free_irq(i, a) lx_irq_free(a)
#define synchronize_irq(i) ((void)(i))
#define disable_irq(i) ((void)(i))
#define enable_irq(i) ((void)(i))

/* ---- DMA: coherent, identity owned by the device context ---- */
enum dma_data_direction { DMA_BIDIRECTIONAL, DMA_TO_DEVICE, DMA_FROM_DEVICE };
void *lx_dma_alloc(size_t, dma_addr_t *);
void lx_dma_free(void *, size_t);
dma_addr_t lx_dma_map(void *, size_t);
#define DMA_BIT_MASK(n) (((n) == 64) ? ~0ULL : ((1ULL << (n)) - 1))
#define dma_alloc_coherent(d, n, a, g) ((void)(d), lx_dma_alloc(n, a))
#define dma_free_coherent(d, n, v, a) ((void)(d), lx_dma_free(v, n))
#define dma_map_single(d, v, n, dir) ((void)(d), lx_dma_map(v, n))
#define dma_unmap_single(d, a, n, dir) ((void)(d))
#define dma_mapping_error(d, a) ((a) == 0)
/* Memory is coherent. Drivers repeat this call while a buffer whose index
 * was already announced is still on its way over the bus, so give it time. */
#define dma_sync_single_for_cpu(d, a, n, dir) do { for (int _i = 0; _i < 32; _i++) __builtin_ia32_pause(); barrier(); } while (0)
#define dma_sync_single_for_device(d, a, n, dir) barrier()
/* Fails when the area lies above it. Without a call, 32 bits are assumed. */
int lx_dma_mask(u64 mask);
void lx_dma_reset(void);
#define dma_set_mask_and_coherent(d, m) lx_dma_mask(m)
#define dma_set_mask(d, m) lx_dma_mask(m)
#define dma_set_coherent_mask(d, m) 0

/* ---- PCI ---- */
struct pci_bus { struct pci_dev *self; };
struct pci_dev { struct device dev; struct pci_bus *bus; u16 vendor, device, subsystem_vendor, subsystem_device; u8 revision; int irq; };
struct pci_device_id { u32 vendor, device, subvendor, subdevice, class, class_mask; unsigned long driver_data; };
struct dev_pm_ops { int unused; };
#define SIMPLE_DEV_PM_OPS(n, a, b) const struct dev_pm_ops n = { 0 }
#define __maybe_unused __attribute__((unused))
struct device_driver { const struct dev_pm_ops *pm; };
struct pci_driver { const char *name; const struct pci_device_id *id_table; int (*probe)(struct pci_dev *, const struct pci_device_id *); void (*remove)(struct pci_dev *); void (*shutdown)(struct pci_dev *); struct device_driver driver; const void *err_handler; };
/* The host starts a driver through its exported descriptor. */
#define module_pci_driver(d) struct pci_driver *lx_driver_##d(void) { return &d; }
#define PCI_ANY_ID 0xffffffffU
#define PCI_DEVICE(v, d) .vendor = (v), .device = (d), .subvendor = PCI_ANY_ID, .subdevice = PCI_ANY_ID
#define PCI_VENDOR_ID_REALTEK 0x10ec
#define PCI_VENDOR_ID_INTEL 0x8086
#define PCI_VENDOR_ID_ASMEDIA 0x1b21
#define to_pci_dev(d) ((d)->pdev)
int lx_pci_read(struct pci_dev *, int off, int size, u32 *);
int lx_pci_write(struct pci_dev *, int off, int size, u32);
static inline int pci_read_config_byte(struct pci_dev *p, int o, u8 *v) { u32 x = 0; int r = lx_pci_read(p, o, 1, &x); *v = x; return r; }
static inline int pci_read_config_word(struct pci_dev *p, int o, u16 *v) { u32 x = 0; int r = lx_pci_read(p, o, 2, &x); *v = x; return r; }
static inline int pci_read_config_dword(struct pci_dev *p, int o, u32 *v) { return lx_pci_read(p, o, 4, v); }
#define pci_write_config_byte(p, o, v) lx_pci_write(p, o, 1, v)
#define pci_write_config_word(p, o, v) lx_pci_write(p, o, 2, v)
#define pci_write_config_dword(p, o, v) lx_pci_write(p, o, 4, v)
int lx_pcie_capability(struct pci_dev *, int reg, u16 *);
#define pcie_capability_read_word(p, r, v) lx_pcie_capability(p, r, v)
int lx_pcie_capability_set(struct pci_dev *, int reg, u16 bits);
#define pcie_capability_set_word(p, r, v) lx_pcie_capability_set(p, r, v)
/* The host puts the function to rest itself after the driver has ended. */
#define PCI_D3hot 3
#define pci_set_power_state(p, s) ((void)(p), (void)(s))
int lx_pci_ext_capability(struct pci_dev *, int id);
#define pci_find_ext_capability(p, i) lx_pci_ext_capability(p, i)
#define pci_upstream_bridge(p) ((struct pci_dev *)NULL)
#define PCI_EXP_LNKCTL 0x10
#define PCI_EXP_DEVCTL2 0x28
#define PCI_EXP_LNKCTL_ASPM_L0S 1
#define PCI_EXP_LNKCTL_ASPM_L1 2
#define PCI_EXP_LNKCTL_CLKREQ_EN 0x100
#define PCI_EXP_DEVCTL2_LTR_EN 0x400
#define PCI_EXP_DEVCTL2_COMP_TMOUT_DIS 0x10
#define PCI_EXT_CAP_ID_L1SS 0x1e
#define PCI_L1SS_CTL1 8
#define PCI_L1SS_CTL1_L1SS_MASK 0xf
void *lx_pci_iomap(struct pci_dev *, int bar);
#define pci_iomap(p, b, n) lx_pci_iomap(p, b)
#define pci_iounmap(p, a) ((void)(p), (void)(a))
#define pci_resource_len(p, b) 0
#define pci_enable_device(p) 0
#define pci_disable_device(p) ((void)(p))
#define pci_set_master(p) ((void)(p))
#define pci_clear_master(p) ((void)(p))
#define pci_request_regions(p, n) 0
#define pci_release_regions(p) ((void)(p))
#define pci_alloc_irq_vectors(p, a, b, f) 1
#define pci_free_irq_vectors(p) ((void)(p))
#define pci_irq_vector(p, n) 0
#define PCI_IRQ_INTX 1
#define PCI_IRQ_MSI 2
#define pci_set_drvdata(p, v) dev_set_drvdata(&(p)->dev, v)
#define pci_get_drvdata(p) dev_get_drvdata(&(p)->dev)

/* ---- firmware files, verified by the host before use ---- */
struct firmware { size_t size; const u8 *data; void *priv; };
int lx_firmware(const struct firmware **, const char *);
#define request_firmware(f, n, d) ((void)(d), lx_firmware(f, n))
#define firmware_request_nowarn(f, n, d) ((void)(d), lx_firmware(f, n))
typedef void (*lx_firmware_callback)(const struct firmware *, void *);
void lx_firmware_closing(bool closing);
int lx_request_firmware(const char *, void *, lx_firmware_callback);
#define request_firmware_nowait(module, event, name, dev, flags, arg, cb) \
	((void)(dev), lx_request_firmware(name, arg, cb))
void lx_firmware_release(const struct firmware *);
#define release_firmware(f) lx_firmware_release(f)

/* ---- identification hooks without a host counterpart ---- */
enum { DMI_SYS_VENDOR, DMI_PRODUCT_NAME, DMI_BOARD_NAME };
struct dmi_system_id { const char *ident; struct { int slot; const char *substr; } matches[4]; void *driver_data; int (*callback)(const struct dmi_system_id *); };
#define DMI_MATCH(a, b) { 0, b }
#define dmi_check_system(l) ((void)(l), 0)
#define dmi_first_match(l) ((const struct dmi_system_id *)NULL)
