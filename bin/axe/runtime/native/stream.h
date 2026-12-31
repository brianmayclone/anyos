// The stream to the desktop and to further processes of the app.
#pragma once
#include <jni.h>
#include <stdint.h>

namespace axe {
void host_root(JNIEnv *, jclass, jlong l);
jboolean host_connect(JNIEnv *, jclass);
// For the services that all apps share: a window that comes and goes.
void host_attach(JNIEnv *, jclass, jint fd);
void host_detach(JNIEnv *, jclass);
void host_size(JNIEnv *, jclass, jint w, jint h);
jlongArray host_next(JNIEnv *e, jclass);
void host_send(JNIEnv *e, jclass, jint type, jbyteArray data);
void host_front(JNIEnv *, jclass, jint process);
jint host_spawn(JNIEnv *e, jclass, jstring name, jboolean isolated, jboolean window);
}  // namespace axe

// A further process asks the first to start the app again.
bool axe_ask_restart();
void axe_send(uint32_t type, const char *text);
// Only from the first process. The descriptor stays open here.
bool axe_pass(uint32_t type, int fd);
// No message may be cut off in the middle when the program is replaced.
bool axe_hold_output();
