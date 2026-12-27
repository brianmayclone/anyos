#pragma once
#include <jni.h>
#include <stdint.h>

void axe_textures(JNIEnv *e);
// The object behind a Bitmap begins with the pointer to the shared bitmap.
void *axe_shared(jlong bitmap);
// Fill a shared bitmap with this picture, scaled to its size. The stride counts pixels.
bool axe_fill(void *bitmap, const uint32_t *from, int stride, int width, int height);
