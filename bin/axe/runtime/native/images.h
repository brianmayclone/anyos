#pragma once
#include <android/hardware_buffer.h>
#include <android/rect.h>
#include <jni.h>
#include <stdint.h>

#include <vector>

void axe_images(JNIEnv *e);
// The visible part of a buffer in any format as RGBA.
bool axe_pixels(AHardwareBuffer *b, ARect crop, int dataspace, bool opaque, std::vector<uint32_t> &out, int &width, int &height);
// Turn a picture: mirrored first (1 left and right, 2 top and bottom), then a quarter to the right (4).
void axe_turn(std::vector<uint32_t> &picture, int &width, int &height, uint32_t turn);
