#include "layers.h"
#include "queue.h"

#include <algorithm>

namespace axe {
std::mutex mutex;
std::condition_variable changed;
bool dirty, acknowledged = true;
bool drawn;
Layer *root;

void retain(Layer *l) { if (l) l->refs++; }
void attach(Layer *l, Layer *parent) {
  if (l->parent) {
    auto &v = l->parent->children;
    v.erase(std::remove(v.begin(), v.end(), l), v.end());
  }
  l->parent = parent;
  if (parent) parent->children.push_back(l);
}
void order_by(Layer *l, Layer *other) {  // Caller holds the mutex. Null: by the parent.
  for (Layer *o = other; o; o = o->relative ? o->relative : o->parent) if (o == l) return;
  retain(other);
  if (Layer *old = l->relative) {
    auto &v = old->relatives;
    v.erase(std::remove(v.begin(), v.end(), l), v.end());
    release(old);
  }
  l->relative = other;
  if (other) other->relatives.push_back(l);
}
void release(Layer *l) {  // Caller holds the mutex.
  if (!l || --l->refs) return;
  if (l->own) orphan(l->own);
  for (Layer *c : l->children) c->parent = nullptr;
  attach(l, nullptr);
  order_by(l, nullptr);
  if (l->buffer) AHardwareBuffer_release(l->buffer);
  delete l;
}

// Painting. Pixels are premultiplied RGBA.

inline uint32_t scale(uint32_t p, uint32_t f) {  // f in 0..256
  return ((p & 0xff00ff) * f >> 8 & 0xff00ff) | ((p >> 8 & 0xff00ff) * f & 0xff00ff00);
}
inline uint32_t over(uint32_t s, uint32_t d) {
  uint32_t a = s >> 24;
  return a == 255 ? s : s + scale(d, 256 - a - (a >> 7));
}
Rect intersect(Rect a, Rect b) { return {std::max(a.l, b.l), std::max(a.t, b.t), std::min(a.r, b.r), std::min(a.b, b.b)}; }
Rect bounds(const Matrix &m, float l, float t, float r, float b) {
  float xs[] = {m.a * l + m.c * t, m.a * r + m.c * t, m.a * l + m.c * b, m.a * r + m.c * b};
  float ys[] = {m.b * l + m.d * t, m.b * r + m.d * t, m.b * l + m.d * b, m.b * r + m.d * b};
  auto x = std::minmax_element(xs, xs + 4), y = std::minmax_element(ys, ys + 4);
  return {(int)floorf(*x.first + m.x + .5f), (int)floorf(*y.first + m.y + .5f),
          (int)floorf(*x.second + m.x + .5f), (int)floorf(*y.second + m.y + .5f)};
}

void draw(const Target &t, Layer *l, const Matrix &m, Rect clip, float alpha) {
  uint32_t f = (uint32_t)(alpha * 256 + .5f);
  if (l->solid && l->color[0] >= 0 && l->crop.valid()) {
    Rect r = intersect(clip, bounds(m, l->crop.l, l->crop.t, l->crop.r, l->crop.b));
    uint32_t p = 0xff000000u;
    for (int i = 0; i < 3; i++) p |= (uint32_t)(std::clamp(l->color[i], 0.f, 1.f) * 255 + .5f) << (8 * i);
    p = scale(p, f);
    for (int y = r.t; y < r.b; y++) for (int x = r.l; x < r.r; x++) {
      uint32_t &d = t.pixels[y * t.width + x];
      d = over(p, d);
    }
  }
  if (!l->buffer) return;
  AHardwareBuffer_Desc desc;
  AHardwareBuffer_describe(l->buffer, &desc);
  void *base;
  if (AHardwareBuffer_lock(l->buffer, AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN, -1, nullptr, &base)) return;
  Rect src = l->source.valid() ? l->source : Rect{0, 0, (int)desc.width, (int)desc.height};
  Rect dst = l->dest.valid() ? l->dest : Rect{0, 0, src.r - src.l, src.b - src.t};
  Rect r = intersect(clip, bounds(m, dst.l, dst.t, dst.r, dst.b));
  bool rgb565 = desc.format == AHARDWAREBUFFER_FORMAT_R5G6B5_UNORM;
  bool solid = l->opaque || rgb565 || desc.format == AHARDWAREBUFFER_FORMAT_R8G8B8X8_UNORM;
  float sx = (float)(src.r - src.l) / (dst.r - dst.l), sy = (float)(src.b - src.t) / (dst.b - dst.t);
  float det = m.a * m.d - m.b * m.c;
  bool plain = !rgb565 && m.a == 1 && m.d == 1 && !m.b && !m.c && sx == 1 && sy == 1;
  int px = (int)floorf(m.x + .5f), py = (int)floorf(m.y + .5f);
  for (int y = r.t; det && y < r.b; y++) {
    uint32_t *d = t.pixels + (size_t)y * t.width;
    if (plain) {
      auto *s = (const uint32_t *)base + (size_t)(y - py - dst.t + src.t) * desc.stride - px - dst.l + src.l;
      if (solid && f == 256) for (int x = r.l; x < r.r; x++) d[x] = s[x] | 0xff000000u;
      else if (f == 256) for (int x = r.l; x < r.r; x++) d[x] = over(s[x], d[x]);
      else for (int x = r.l; x < r.r; x++) d[x] = over(scale(solid ? s[x] | 0xff000000u : s[x], f), d[x]);
      continue;
    }
    for (int x = r.l; x < r.r; x++) {
      float dx = x + .5f - m.x, dy = y + .5f - m.y;
      float u = ((m.d * dx - m.c * dy) / det - dst.l) * sx, v = ((m.a * dy - m.b * dx) / det - dst.t) * sy;
      int ix = std::clamp((int)u + src.l, src.l, src.r - 1), iy = std::clamp((int)v + src.t, src.t, src.b - 1);
      uint32_t s;
      if (rgb565) {
        uint16_t q = ((const uint16_t *)base)[(size_t)iy * desc.stride + ix];
        s = 0xff000000u | (q >> 11) * 255 / 31 | (q >> 5 & 63) * 255 / 63 << 8 | (q & 31) * 255 / 31 << 16;
      } else s = ((const uint32_t *)base)[(size_t)iy * desc.stride + ix];
      if (solid) s |= 0xff000000u;
      d[x] = over(f == 256 ? s : scale(s, f), d[x]);
    }
  }
  AHardwareBuffer_unlock(l->buffer, nullptr);
}

bool enter(Layer *l, Place &p) {  // From the place of the parent to that of l.
  if (l->hidden) return false;
  const Matrix m = p.m;
  Matrix &n = p.m;
  n.a = m.a * l->a + m.c * l->c; n.c = m.a * l->b + m.c * l->d;
  n.b = m.b * l->a + m.d * l->c; n.d = m.b * l->b + m.d * l->d;
  n.x = m.x + m.a * l->x + m.c * l->y;
  n.y = m.y + m.b * l->x + m.d * l->y;
  if (l->crop.valid()) p.clip = intersect(p.clip, bounds(n, l->crop.l, l->crop.t, l->crop.r, l->crop.b));
  p.alpha *= l->alpha;
  return p.clip.valid();
}
bool locate(const Target &t, Layer *l, Place &p) {  // The place of the parent of l.
  if (l == root) { p = {{}, {0, 0, t.width, t.height}, 1}; return true; }
  return l->parent && locate(t, l->parent, p) && enter(l->parent, p);
}
void paint(const Target &t, Layer *l, Place p) {
  if (!enter(l, p)) return;
  std::vector<Layer *> order;
  for (Layer *c : l->children) if (!c->relative) order.push_back(c);
  order.insert(order.end(), l->relatives.begin(), l->relatives.end());
  std::stable_sort(order.begin(), order.end(), [](Layer *a, Layer *b) { return a->z < b->z; });
  auto one = [&](Layer *c) {
    Place from = p;
    if (!c->relative || locate(t, c, from)) paint(t, c, from);
  };
  size_t i = 0;
  for (; i < order.size() && order[i]->z < 0; i++) one(order[i]);
  if (p.alpha > 0) draw(t, l, p.m, p.clip, p.alpha);
  if (l->buffer) drawn = true;
  for (; i < order.size(); i++) one(order[i]);
}

void set_buffer(Layer *l, AHardwareBuffer *b) {  // Takes ownership of b.
  if (l->buffer) AHardwareBuffer_release(l->buffer);
  l->buffer = b;
}

void invalidate() { dirty = true; changed.notify_all(); }
}  // namespace axe
