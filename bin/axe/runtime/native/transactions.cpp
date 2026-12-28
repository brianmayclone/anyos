#include "transactions.h"
#include "display.h"
#include "host.h"
#include "layers.h"
#include "queue.h"

#include <android/hardware_buffer.h>

#include <functional>
#include <mutex>
#include <vector>

extern "C" AHardwareBuffer *AHardwareBuffer_fromHardwareBuffer(JNIEnv *, jobject);

namespace axe {
namespace {
struct Transaction {
  std::vector<std::function<void()>> steps;
  std::vector<jobject> committed;
};
inline Transaction *T(jlong t) { return (Transaction *)t; }
template <class F> void step(jlong t, jlong layer, F f) {
  auto *l = (Layer *)layer;
  if (!l) return;
  retain(l);
  T(t)->steps.push_back([l, f] { f(l); release(l); });
}

}  // namespace

// SurfaceControl
jlong sc_create(JNIEnv *, jclass, jobject, jstring, jint w, jint h, jint, jint flags, jlong parent, jobject) {
  std::lock_guard<std::mutex> g(mutex);
  auto *l = new Layer;
  l->hidden = flags & 4;
  l->width = w;
  l->height = h;
  l->opaque = flags & 0x400;
  l->solid = (flags & 0xf0000) == 0x20000;
  attach(l, (Layer *)parent);
  return (jlong)l;
}
void sc_free(void *p) {
  { std::lock_guard<std::mutex> g(mutex); release((Layer *)p); invalidate(); }
  destroy_orphans();
}
jlong sc_finalizer(JNIEnv *, jclass) { return (jlong)sc_free; }
jlong sc_copy(JNIEnv *, jclass, jlong l) { retain((Layer *)l); return l; }
jlong sc_handle(JNIEnv *, jclass, jlong l) { return l; }
void sc_disconnect(JNIEnv *, jclass, jlong) {}
void t_free(void *p) {
  auto *t = (Transaction *)p;
  JNIEnv *e;
  if (!t->committed.empty() && axe_vm()->GetEnv((void **)&e, JNI_VERSION_1_6) == JNI_OK)
    for (jobject o : t->committed) e->DeleteGlobalRef(o);
  delete t;
}
jlong t_create(JNIEnv *, jclass) { return (jlong) new Transaction; }
jlong t_finalizer(JNIEnv *, jclass) { return (jlong)t_free; }
void t_apply(JNIEnv *e, jclass, jlong t, jboolean, jboolean) {
  {
    std::lock_guard<std::mutex> g(mutex);
    for (auto &f : T(t)->steps) f();
    T(t)->steps.clear();
    invalidate();
  }
  std::vector<jobject> done;
  done.swap(T(t)->committed);
  for (jobject o : done) {
    jclass c = e->GetObjectClass(o);
    e->CallVoidMethod(o, e->GetMethodID(c, "onTransactionCommitted", "()V"));
    e->DeleteGlobalRef(o);
  }
}
void t_merge(JNIEnv *, jclass, jlong t, jlong o) {
  for (auto &f : T(o)->steps) T(t)->steps.push_back(std::move(f));
  for (jobject c : T(o)->committed) T(t)->committed.push_back(c);
  T(o)->steps.clear();
  T(o)->committed.clear();
}
void t_clear(JNIEnv *, jclass, jlong t) { T(t)->steps.clear(); }
void t_committed(JNIEnv *e, jclass, jlong t, jobject l) { T(t)->committed.push_back(e->NewGlobalRef(l)); }
void t_layer(JNIEnv *, jclass, jlong t, jlong l, jint z) { step(t, l, [=](Layer *o) { o->z = z; order_by(o, nullptr); }); }
void t_relative(JNIEnv *, jclass, jlong t, jlong l, jlong other, jint z) {
  retain((Layer *)other);
  step(t, l, [=](Layer *o) { o->z = z; order_by(o, (Layer *)other); release((Layer *)other); });
}
void t_position(JNIEnv *, jclass, jlong t, jlong l, jfloat x, jfloat y) { step(t, l, [=](Layer *o) { o->x = x; o->y = y; }); }
void t_scale(JNIEnv *, jclass, jlong t, jlong l, jfloat x, jfloat y) { step(t, l, [=](Layer *o) { o->a = x; o->d = y; o->b = o->c = 0; }); }
void t_matrix(JNIEnv *, jclass, jlong t, jlong l, jfloat a, jfloat b, jfloat c, jfloat d) {
  step(t, l, [=](Layer *o) { o->a = a; o->c = b; o->b = c; o->d = d; });
}
void t_alpha(JNIEnv *, jclass, jlong t, jlong l, jfloat a) { step(t, l, [=](Layer *o) { o->alpha = a; }); }
void t_color(JNIEnv *e, jclass, jlong t, jlong l, jfloatArray a) {
  float c[3];
  e->GetFloatArrayRegion(a, 0, 3, c);
  float r = c[0], g = c[1], b = c[2];
  step(t, l, [=](Layer *o) { o->color[0] = r; o->color[1] = g; o->color[2] = b; });
}
void t_flags(JNIEnv *, jclass, jlong t, jlong l, jint f, jint mask) {
  step(t, l, [=](Layer *o) { if (mask & 1) o->hidden = f & 1; if (mask & 2) o->opaque = f & 2; });
}
void t_crop(JNIEnv *, jclass, jlong t, jlong l, jint a, jint b, jint c, jint d) { step(t, l, [=](Layer *o) { o->crop = {a, b, c, d}; }); }
void t_dest(JNIEnv *, jclass, jlong t, jlong l, jint a, jint b, jint c, jint d) { step(t, l, [=](Layer *o) { o->dest = {a, b, c, d}; }); }
void t_reparent(JNIEnv *, jclass, jlong t, jlong l, jlong p) {
  retain((Layer *)p);
  step(t, l, [=](Layer *o) { attach(o, (Layer *)p); release((Layer *)p); });
}
void t_buffer(JNIEnv *e, jclass, jlong t, jlong l, jobject hb, jlong, jobject) {
  AHardwareBuffer *b = hb ? AHardwareBuffer_fromHardwareBuffer(e, hb) : nullptr;
  if (b) AHardwareBuffer_acquire(b);
  step(t, l, [=](Layer *o) { set_buffer(o, b); });
}

void bind_transactions(JNIEnv *e) {
  bind(e, "android/view/SurfaceControl", {
      {"nativeCreate", "(Landroid/view/SurfaceSession;Ljava/lang/String;IIIIJLandroid/os/Parcel;)J", (void *)sc_create},
      {"nativeCopyFromSurfaceControl", "(J)J", (void *)sc_copy},
      {"nativeGetNativeSurfaceControlFinalizer", "()J", (void *)sc_finalizer},
      {"nativeDisconnect", "(J)V", (void *)sc_disconnect},
      {"nativeGetHandle", "(J)J", (void *)sc_handle},
      {"nativeCreateTransaction", "()J", (void *)t_create},
      {"nativeGetNativeTransactionFinalizer", "()J", (void *)t_finalizer},
      {"nativeApplyTransaction", "(JZZ)V", (void *)t_apply},
      {"nativeMergeTransaction", "(JJ)V", (void *)t_merge},
      {"nativeClearTransaction", "(J)V", (void *)t_clear},
      {"nativeAddTransactionCommittedListener", "(JLandroid/view/SurfaceControl$TransactionCommittedListener;)V", (void *)t_committed},
      {"nativeSetLayer", "(JJI)V", (void *)t_layer},
      {"nativeSetRelativeLayer", "(JJJI)V", (void *)t_relative},
      {"nativeSetPosition", "(JJFF)V", (void *)t_position},
      {"nativeSetScale", "(JJFF)V", (void *)t_scale},
      {"nativeSetMatrix", "(JJFFFF)V", (void *)t_matrix},
      {"nativeSetAlpha", "(JJF)V", (void *)t_alpha},
      {"nativeSetColor", "(JJ[F)V", (void *)t_color},
      {"nativeSetFlags", "(JJII)V", (void *)t_flags},
      {"nativeSetWindowCrop", "(JJIIII)V", (void *)t_crop},
      {"nativeSetDestinationFrame", "(JJIIII)V", (void *)t_dest},
      {"nativeReparent", "(JJJ)V", (void *)t_reparent},
      {"nativeSetBuffer", "(JJLandroid/hardware/HardwareBuffer;JLjava/util/function/Consumer;)V", (void *)t_buffer}});
  redirect(e, "android/view/SurfaceControl", sc_free);
  redirect(e, "android/view/SurfaceControl$Transaction", t_free);
}
}  // namespace axe
