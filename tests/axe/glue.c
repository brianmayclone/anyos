// Single-thread app glue for the optional Android NDK example. AXE's
// ALooper_pollOnce dispatches the activity callbacks on the calling thread.
#include <android_native_app_glue.h>
static struct android_app app;

static void focus(ANativeActivity *a, int active) {
  app.onAppCmd(&app, active ? APP_CMD_GAINED_FOCUS : APP_CMD_LOST_FOCUS);
}
static void attach(ANativeActivity *a, ANativeWindow *w) {
  app.window = w;
  app.onAppCmd(&app, APP_CMD_INIT_WINDOW);
}
static void detach(ANativeActivity *a, ANativeWindow *w) {
  app.onAppCmd(&app, APP_CMD_TERM_WINDOW);
  app.window = 0;
}
static void destroy(ANativeActivity *a) { app.destroyRequested = 1; }
void ANativeActivity_onCreate(ANativeActivity *activity, void *saved,
                              size_t size) {
  app.activity = activity;
  activity->callbacks->onWindowFocusChanged = focus;
  activity->callbacks->onNativeWindowCreated = attach;
  activity->callbacks->onNativeWindowDestroyed = detach;
  activity->callbacks->onDestroy = destroy;
  android_main(&app);
}
