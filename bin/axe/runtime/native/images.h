#pragma once
#include <android/hardware_buffer.h>
#include <android/rect.h>
#include <jni.h>
#include <stdint.h>

#include <vector>

void axe_images(JNIEnv *e);
// The visible part of a buffer in any format as RGBA.
bool axe_pixels(AHardwareBuffer *b, ARect crop, int dataspace, bool opaque, std::vector<uint32_t> &out, int &width, int &height);
