#pragma once
#include <jni.h>

void axe_library(JNIEnv *);
bool axe_of_user(const char *path);
// A descriptor, -1 if it is refused, or -2 if this is a file like any other.
int axe_open_of_user(const char *path, int flags);
