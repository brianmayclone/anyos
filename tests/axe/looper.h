// Single-surface event loop for apps with a blocking poll and one pending
// Choreographer frame. Time is measured in monotonic nanoseconds.
static int started, focused, finished;
static void (*frame)(long, void *);
static void *frame_data;

static int64_t monotonic_ns(void) {
  long now[2];
  if (io(228, 1, now, 0))
    terminate(4);
  return now[0] * 1000000000L + now[1];
}
static void *AChoreographer_getInstance(void) { return &frame; }
static void AChoreographer_postFrameCallback(void *scheduler,
                                             void (*callback)(long, void *),
                                             void *data) {
  frame = callback;
  frame_data = data;
}

static int poll_event(void) {
  if (finished)
    return -4;
  if (!started) {
    started = focused = 1;
    CALL(onStart);
    CALL(onResume);
    CALL(onInputQueueCreated, &queue);
    CALL(onNativeWindowCreated, &window);
    CALL(onWindowFocusChanged, 1);
    return -2;
  }
  int32_t event[3];
  if (transfer(0, event, sizeof event) || event[0] == 6) {
    if (focused) {
      CALL(onWindowFocusChanged, 0);
      CALL(onPause);
    }
    CALL(onNativeWindowDestroyed, &window);
    CALL(onInputQueueDestroyed, &queue);
    CALL(onStop);
    CALL(onDestroy);
    finished = 1;
    return -2;
  }
  int kind = event[0];
  if (kind == 2 && !focused) {
    focused = 1;
    CALL(onResume);
    CALL(onWindowFocusChanged, 1);
  }
  if (kind == 3 && focused) {
    focused = 0;
    CALL(onWindowFocusChanged, 0);
    CALL(onPause);
    queue.head = queue.tail;
    frame = 0;
  }
  if (focused && kind == 1) {
    if (frame) {
      void (*callback)(long, void *) = frame;
      frame = 0;
      callback(monotonic_ns(), frame_data);
    } else {
      CALL(onNativeWindowRedrawNeeded, &window);
    }
  }
  if (focused && (kind == 4 || kind == 5) && queue.tail - queue.head < 16 &&
      (unsigned)event[1] < 256 && (unsigned)event[2] < 160) {
    queue.items[queue.tail++ % 16] =
        (AInputEvent){kind - 4, event[1], event[2]};
  }
  return -2;
}
int ALooper_pollOnce(int timeout, int *fd, int *events, void **data) {
  if (timeout != -1)
    return -4;
  if (fd)
    *fd = -1;
  if (events)
    *events = 0;
  if (data)
    *data = 0;
  return poll_event();
}

// Error paths have no logcat or formatted allocator in the bootstrap ABI.
static int unsupported_log(int priority, const char *tag, const char *fmt,
                           ...) {
  return -1;
}
static int unsupported_format(char **out, const char *fmt, void *args) {
  *out = 0;
  return -1;
}
static void abort_message(const char *msg) {}
static void abort_activity(void) { terminate(134); }
