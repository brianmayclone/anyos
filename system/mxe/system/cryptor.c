// CCCryptor: AES with a key that the program gives, as ECB, CBC, CTR and CFB.
// The cipher itself is that of BearSSL, whose time does not depend on the data.
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "bearssl_block.h"
extern int memset_s(void *, size_t, int, size_t);

enum { ENCRYPT, DECRYPT };
enum { AES = 0 };
enum { PADDING = 1, ECB_OPTION = 2 }; // options of CCCrypt and CCCryptorCreate
enum { ECB = 1, CBC, CFB, CTR };
enum { GOOD = 0, WRONG = -4300, TOO_SMALL = -4301, NO_MEMORY = -4302, NOT_ALIGNED = -4303, DAMAGED = -4304, NOT_THERE = -4305 };
enum { BLOCK = 16 };

struct cryptor {
  union { br_aes_ct64_cbcenc_keys enc; br_aes_ct64_cbcdec_keys dec; } key;
  uint8_t chain[BLOCK]; // the block before, or the counter
  uint8_t kept[BLOCK];  // input that is not yet a block, or the rest of the key stream
  size_t used;          // bytes of it that count
  int mode;
  bool decrypt, padded;
};

static bool streams(const struct cryptor *c) { return c->mode == CFB || c->mode == CTR; }

static void blocks(struct cryptor *c, uint8_t *p, size_t n) {
  if (c->mode == CBC) {
    if (c->decrypt) br_aes_ct64_cbcdec_run(&c->key.dec, c->chain, p, n);
    else br_aes_ct64_cbcenc_run(&c->key.enc, c->chain, p, n);
    return;
  }
  for (; n; p += BLOCK, n -= BLOCK) {
    uint8_t none[BLOCK] = {0};
    if (c->decrypt) br_aes_ct64_cbcdec_run(&c->key.dec, none, p, BLOCK);
    else br_aes_ct64_cbcenc_run(&c->key.enc, none, p, BLOCK);
  }
}

// `kept` holds the key stream; `used` bytes of it are gone, 0 means a new one.
static void stream(struct cryptor *c, const uint8_t *in, uint8_t *out, size_t n) {
  for (size_t i = 0; i < n; i++) {
    if (!c->used) {
      uint8_t none[BLOCK] = {0};
      memcpy(c->kept, c->chain, BLOCK);
      br_aes_ct64_cbcenc_run(&c->key.enc, none, c->kept, BLOCK);
      if (c->mode == CTR) for (int k = BLOCK - 1; k >= 0 && !++c->chain[k]; k--);
    }
    uint8_t v = in[i], w = v ^ c->kept[c->used];
    if (c->mode == CFB) c->chain[c->used] = c->decrypt ? v : w;
    out[i] = w;
    c->used = (c->used + 1) % BLOCK;
  }
}

static size_t ready(const struct cryptor *c, size_t n) {
  if (streams(c)) return n;
  size_t all = c->used + n, r = all / BLOCK * BLOCK;
  // The last block holds the padding, so it waits for the end.
  return c->decrypt && c->padded && r && r == all ? r - BLOCK : r;
}

int CCCryptorReset(struct cryptor *c, const void *iv) {
  if (!c) return WRONG;
  if (iv) memcpy(c->chain, iv, BLOCK); else memset(c->chain, 0, BLOCK);
  c->used = 0;
  return GOOD;
}

int CCCryptorCreateWithMode(uint32_t op, uint32_t mode, uint32_t kind, uint32_t padding, const void *iv, const void *key, size_t len, const void *tweak, size_t tweak_len, int rounds, uint32_t options, struct cryptor **out) {
  if (!out || !key || op > DECRYPT || padding > 1) return WRONG;
  *out = NULL;
  if (kind != AES || mode < ECB || mode > CTR || rounds) return NOT_THERE;
  if (len != 16 && len != 24 && len != 32) return WRONG;
  struct cryptor *c = calloc(1, sizeof *c);
  if (!c) return NO_MEMORY;
  c->mode = (int)mode; c->decrypt = op == DECRYPT; c->padded = padding && !streams(c);
  if (c->decrypt && !streams(c)) br_aes_ct64_cbcdec_init(&c->key.dec, key, len);
  else br_aes_ct64_cbcenc_init(&c->key.enc, key, len);
  CCCryptorReset(c, iv);
  *out = c;
  return GOOD;
}
int CCCryptorCreate(uint32_t op, uint32_t kind, uint32_t options, const void *key, size_t len, const void *iv, struct cryptor **out) {
  return CCCryptorCreateWithMode(op, options & ECB_OPTION ? ECB : CBC, kind, (options & PADDING) != 0, iv, key, len, NULL, 0, 0, 0, out);
}
int CCCryptorRelease(struct cryptor *c) {
  if (c) { memset_s(c, sizeof *c, 0, sizeof *c); free(c); }
  return GOOD;
}
size_t CCCryptorGetOutputLength(struct cryptor *c, size_t n, bool last) {
  if (!c) return 0;
  if (streams(c)) return n;
  size_t all = c->used + n;
  return !last ? all / BLOCK * BLOCK : c->padded ? (all / BLOCK + 1) * BLOCK : all;
}

int CCCryptorUpdate(struct cryptor *c, const void *in, size_t n, void *out, size_t room, size_t *moved) {
  if (moved) *moved = 0;
  if (!c || (n && !in)) return WRONG;
  size_t give = ready(c, n);
  if (give > room) return TOO_SMALL;
  if (give && !out) return WRONG;
  if (moved) *moved = give;
  if (streams(c)) { stream(c, in, out, n); return GOOD; }
  const uint8_t *p = in;
  uint8_t *q = out, part[1024];
  // In parts, because the program may use one buffer for both.
  while (give) {
    size_t m = give < sizeof part ? give : sizeof part, own = c->used;
    memcpy(part, c->kept, own);
    memcpy(part + own, p, m - own);
    p += m - own; n -= m - own; c->used = 0;
    // What the output will cover has to be read before.
    size_t next = give > m ? 0 : n;
    if (next) { memcpy(c->kept, p, next); c->used = next; n = 0; }
    blocks(c, part, m);
    if (give > m && q + m > p && q < p) { // the output passes the input by what was kept
      size_t over = (size_t)(q + m - p);
      if (over > n) over = n;
      if (over > BLOCK) over = BLOCK; // only for buffers that overlap in a way that is not allowed
      memcpy(c->kept, p, over); c->used = over; p += over; n -= over;
    }
    memcpy(q, part, m);
    q += m; give -= m;
  }
  if (n) { memcpy(c->kept + c->used, p, n); c->used += n; }
  memset_s(part, sizeof part, 0, sizeof part);
  return GOOD;
}

int CCCryptorFinal(struct cryptor *c, void *out, size_t room, size_t *moved) {
  if (moved) *moved = 0;
  if (!c) return WRONG;
  if (streams(c)) return GOOD;
  if (!c->padded) return c->used ? NOT_ALIGNED : GOOD;
  uint8_t last[BLOCK];
  size_t n = BLOCK;
  if (!c->decrypt) {
    if (room < BLOCK) return TOO_SMALL;
    memcpy(last, c->kept, c->used);
    memset(last + c->used, (int)(BLOCK - c->used), BLOCK - c->used);
    blocks(c, last, BLOCK);
  } else {
    if (c->used != BLOCK) return c->used ? NOT_ALIGNED : DAMAGED;
    uint8_t chain[BLOCK];
    memcpy(chain, c->chain, BLOCK); memcpy(last, c->kept, BLOCK);
    blocks(c, last, BLOCK);
    uint8_t pad = last[BLOCK - 1];
    bool bad = pad < 1 || pad > BLOCK;
    for (size_t i = 0; i < BLOCK; i++) bad |= i + pad >= BLOCK && last[i] != pad;
    if (bad) return DAMAGED;
    n = (size_t)(BLOCK - pad);
    if (room < n) { memcpy(c->chain, chain, BLOCK); return TOO_SMALL; }
  }
  if (n) { if (!out) return WRONG; memcpy(out, last, n); }
  c->used = 0;
  if (moved) *moved = n;
  return GOOD;
}

int CCCrypt(uint32_t op, uint32_t kind, uint32_t options, const void *key, size_t len, const void *iv, const void *in, size_t n, void *out, size_t room, size_t *moved) {
  if (moved) *moved = 0;
  struct cryptor *c;
  int e = CCCryptorCreate(op, kind, options, key, len, iv, &c);
  if (e) return e;
  size_t first = 0, rest = 0, need = c->padded ? (op == ENCRYPT ? (n / BLOCK + 1) * BLOCK : 0) : n;
  if (n % BLOCK && (op == DECRYPT || !c->padded)) e = NOT_ALIGNED;
  else if (need > room) { e = TOO_SMALL; if (moved) *moved = need; }
  else if (!(e = CCCryptorUpdate(c, in, n, out, room, &first)) && !(e = CCCryptorFinal(c, (uint8_t *)out + first, room - first, &rest)) && moved) *moved = first + rest;
  CCCryptorRelease(c);
  return e;
}
