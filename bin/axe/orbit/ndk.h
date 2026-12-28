// The functions of Android that Orbit uses, so that building it needs no SDK.
#pragma once
#include <stddef.h>
#include <stdint.h>
typedef struct ANativeWindow ANativeWindow;
typedef struct AInputQueue AInputQueue;
typedef struct AInputEvent AInputEvent;
typedef struct ARect ARect;
typedef struct ALooper ALooper;
typedef struct AChoreographer AChoreographer;
typedef struct ANativeActivity ANativeActivity;
typedef struct {
  void (*onStart)(ANativeActivity *);
  void (*onResume)(ANativeActivity *);
  void *(*onSaveInstanceState)(ANativeActivity *, size_t *);
  void (*onPause)(ANativeActivity *);
  void (*onStop)(ANativeActivity *);
  void (*onDestroy)(ANativeActivity *);
  void (*onWindowFocusChanged)(ANativeActivity *, int);
  void (*onNativeWindowCreated)(ANativeActivity *, ANativeWindow *);
  void (*onNativeWindowResized)(ANativeActivity *, ANativeWindow *);
  void (*onNativeWindowRedrawNeeded)(ANativeActivity *, ANativeWindow *);
  void (*onNativeWindowDestroyed)(ANativeActivity *, ANativeWindow *);
  void (*onInputQueueCreated)(ANativeActivity *, AInputQueue *);
  void (*onInputQueueDestroyed)(ANativeActivity *, AInputQueue *);
  void (*onContentRectChanged)(ANativeActivity *, const ARect *);
  void (*onConfigurationChanged)(ANativeActivity *);
  void (*onLowMemory)(ANativeActivity *);
} ANativeActivityCallbacks;
struct ANativeActivity {
  ANativeActivityCallbacks *callbacks;
  void *vm, *env, *clazz;
  const char *internalDataPath, *externalDataPath;
  int32_t sdkVersion;
  void *instance, *assetManager;
  const char *obbPath;
};
typedef struct {
  int32_t width, height, stride, format;
  void *bits;
  uint32_t reserved[6];
} ANativeWindow_Buffer;
enum {
  ALOOPER_POLL_CALLBACK = -2,
  WINDOW_FORMAT_RGBA_8888 = 1,
  AINPUT_EVENT_TYPE_MOTION = 2,
  AMOTION_EVENT_ACTION_DOWN = 0
};
void ANativeActivity_onCreate(ANativeActivity *, void *, size_t);
int32_t ANativeWindow_lock(ANativeWindow *, ANativeWindow_Buffer *, ARect *);
int32_t ANativeWindow_unlockAndPost(ANativeWindow *);
int32_t ANativeWindow_getWidth(ANativeWindow *);
int32_t ANativeWindow_getHeight(ANativeWindow *);
int32_t ANativeWindow_setBuffersGeometry(ANativeWindow *, int32_t, int32_t, int32_t);
ALooper *ALooper_forThread(void);
AChoreographer *AChoreographer_getInstance(void);
void AChoreographer_postFrameCallback64(AChoreographer *, void (*)(int64_t, void *), void *);
void AInputQueue_attachLooper(AInputQueue *, ALooper *, int, int (*)(int, int, void *), void *);
void AInputQueue_detachLooper(AInputQueue *);
int32_t AInputQueue_preDispatchEvent(AInputQueue *, AInputEvent *);
int32_t AInputQueue_getEvent(AInputQueue *, AInputEvent **);
void AInputQueue_finishEvent(AInputQueue *, AInputEvent *, int);
int32_t AInputEvent_getType(const AInputEvent *);
int32_t AMotionEvent_getAction(const AInputEvent *);
float AMotionEvent_getX(const AInputEvent *, size_t);
float AMotionEvent_getY(const AInputEvent *, size_t);
