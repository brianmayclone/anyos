// The connection of the app to its window.
#pragma once
#include <jni.h>

JavaVM *axe_vm();
// Ask the desktop for the microphone, or give it back.
void axe_record(bool on);
