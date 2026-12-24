#pragma once
#include <jni.h>
#include <stdint.h>

#include <vector>

void axe_camera(JNIEnv *e);
// A picture from the desktop.
void axe_picture(std::vector<uint8_t> &&data, int format, int w, int h);
