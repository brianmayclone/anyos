// The tree of layers of an app and how it becomes one picture.
#pragma once
#include <android/hardware_buffer.h>
#include <stdint.h>

#include <atomic>
#include <condition_variable>
#include <mutex>
#include <vector>

namespace axe {
extern std::mutex mutex;  // Guards the tree and every buffer reference.
extern std::condition_variable changed;
extern bool dirty, acknowledged;
extern bool drawn;     // The last picture has something from the app.

struct Rect { int l = 0, t = 0, r = -1, b = -1; bool valid() const { return r > l && b > t; } };
Rect intersect(Rect a, Rect b);
struct Queue;
struct Layer {
  std::atomic<int> refs{1};
  Layer *parent = nullptr, *relative = nullptr;
  std::vector<Layer *> children;
  std::vector<Layer *> relatives;  // Drawn in the order of this layer, but placed by their parents.
  int z = 0;
  float x = 0, y = 0, a = 1, b = 0, c = 0, d = 1, alpha = 1;
  float color[3] = {-1, -1, -1};
  bool hidden = false, opaque = false, solid = false;
  Rect crop, dest, source;
  AHardwareBuffer *buffer = nullptr;
  int width = 0, height = 0;
  Queue *own = nullptr;  // For an app that draws into the layer itself.
};
extern Layer *root;

void retain(Layer *l);
// All of these with the mutex held.
void attach(Layer *l, Layer *parent);
void order_by(Layer *l, Layer *other);
void release(Layer *l);
void set_buffer(Layer *l, AHardwareBuffer *b);
void invalidate();

// Pixels are premultiplied RGBA.
struct Target { uint32_t *pixels; int width, height; };
struct Matrix { float a = 1, b = 0, c = 0, d = 1, x = 0, y = 0; };
struct Place { Matrix m; Rect clip; float alpha; };
void paint(const Target &t, Layer *l, Place p);
}  // namespace axe
