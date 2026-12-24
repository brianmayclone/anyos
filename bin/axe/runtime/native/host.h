// Entry points that take the place of native methods of Android.
#pragma once
#include <jni.h>

#include <vector>

namespace axe {
void bind(JNIEnv *e, const char *name, const std::vector<JNINativeMethod> &methods);
// Point the registries of a class at another release function.
void redirect(JNIEnv *e, const char *name, void (*f)(void *));
}  // namespace axe
