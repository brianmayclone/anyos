// SurfaceControl and its transactions without a SurfaceFlinger process.
#pragma once
#include <jni.h>

namespace axe {
void bind_transactions(JNIEnv *e);
void t_apply(JNIEnv *e, jclass, jlong t, jboolean, jboolean);
}  // namespace axe
