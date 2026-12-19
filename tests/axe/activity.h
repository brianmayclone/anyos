// Android 14 Activity launch through the framework's own attach method.
// The package and theme below are from the pinned APK's manifest.
// A PhoneWindow and its callback are not a rendered View hierarchy.
static jobject construct_activity_object(JNIEnv *e, const char *name) {
  jclass c = (*e)->FindClass(e, name);
  if (!c)
    return NULL;
  jmethodID ctor = (*e)->GetMethodID(e, c, "<init>", "()V");
  if (!ctor)
    return NULL;
  jobject obj = (*e)->NewObject(e, c, ctor);
  return (*e)->ExceptionCheck(e) ? NULL : obj;
}
static int attach_activity(JNIEnv *e, jobject thread, jobject app,
                           jobject activity, jobject synthetic_file,
                           jobject synthetic_key, jobject launch) {
  jclass appclass = (*e)->GetObjectClass(e, app);
  if (!appclass)
    return 0;
  jmethodID resource =
      (*e)->GetMethodID(e, appclass, "getString", "(I)Ljava/lang/String;");
  if (!resource)
    return 0;
  jstring title = game && !game->label ? (*e)->NewStringUTF(e, game->title) :
      (*e)->CallObjectMethod(e, app, resource, (jint)(game ? game->label : twofas ? 0x7f120023 : 0x7f130030));
  if (!title || (*e)->ExceptionCheck(e))
    return 0;
  jclass a = (*e)->FindClass(e, "android/app/Application");
  if (!a)
    return 0;
  jfieldID apkid =
      (*e)->GetFieldID(e, a, "mLoadedApk", "Landroid/app/LoadedApk;");
  if (!apkid)
    return 0;
  jobject apk = (*e)->GetObjectField(e, app, apkid);
  if (!apk)
    return 0;
  jmethodID appinfo = (*e)->GetMethodID(
      e, a, "getApplicationInfo", "()Landroid/content/pm/ApplicationInfo;");
  if (!appinfo)
    return 0;
  jobject application = (*e)->CallObjectMethod(e, app, appinfo);
  if (!application || (*e)->ExceptionCheck(e))
    return 0;
  jclass application_type = (*e)->GetObjectClass(e, application);
  if (!application_type ||
      !set_int_field(e, application_type, application, "theme", (game ? game->theme : twofas ? 0x7f1302bc : 0x7f1402ba)))
    return 0;
  jmethodID reg = (*e)->GetStaticMethodID(
      e, registry_class, "registerApplication", "(Ljava/lang/Object;)V");
  if (!reg)
    return 0;
  (*e)->CallStaticVoidMethod(e, registry_class, reg, application);
  if ((*e)->ExceptionCheck(e))
    return 0;
  jobject info =
      construct_activity_object(e, "android/content/pm/ActivityInfo");
  if (!info)
    return 0;
  jclass i = (*e)->GetObjectClass(e, info);
  if (!i)
    return 0;
  jfieldID appfield = (*e)->GetFieldID(e, i, "applicationInfo",
                                       "Landroid/content/pm/ApplicationInfo;");
  if (!appfield)
    return 0;
  (*e)->SetObjectField(e, info, appfield, application);
  if ((*e)->ExceptionCheck(e))
    return 0;
  if (!set_string_field(e, i, info, "name",
                        game ? game->launcher : twofas ? (launch ? "com.twofasapp.ui.main.MainActivity" : "com.twofasapp.ui.main.StartActivity") : "com.beemdevelopment.aegis.ui.MainActivity") ||
      !set_string_field(e, i, info, "packageName", game ? game->id : twofas ? "com.twofasapp" : "com.beemdevelopment.aegis"))
    return 0;
  jobject token = construct_activity_object(e, "android/os/Binder");
  if (!token)
    return 0;
  jmethodID task =
      (*e)->GetStaticMethodID(e, registry_class, "registerTask",
                              "(Ljava/lang/Object;Ljava/lang/Object;)V");
  if (!task)
    return 0;
  (*e)->CallStaticVoidMethod(e, registry_class, task, token, info);
  if ((*e)->ExceptionCheck(e))
    return 0;
  jclass c = (*e)->FindClass(e, "android/app/ContextImpl");
  if (!c)
    return 0;
  jmethodID ctx = (*e)->GetStaticMethodID(
      e, c, "createActivityContext",
      "(Landroid/app/ActivityThread;Landroid/app/LoadedApk;Landroid/content/pm/"
      "ActivityInfo;Landroid/os/IBinder;ILandroid/content/res/"
      "Configuration;)Landroid/app/ContextImpl;");
  if (!ctx)
    return 0;
  jobject base = (*e)->CallStaticObjectMethod(e, c, ctx, thread, apk, info,
                                              token, (jint)0, NULL);
  if (!base || (*e)->ExceptionCheck(e))
    return 0;
  const char done[] = "AXE_ACTIVITY_CONTEXT_OK\n";
  write(1, done, sizeof done - 1);
  jobject inst = construct_activity_object(e, "android/app/Instrumentation");
  if (!inst)
    return 0;
  jobject conf =
      construct_activity_object(e, "android/content/res/Configuration");
  if (!conf)
    return 0;
  jclass intent_type = (*e)->FindClass(e, "android/content/Intent");
  if (!intent_type)
    return 0;
  jmethodID intent_ctor =
      (*e)->GetMethodID(e, intent_type, "<init>",
                        "(Landroid/content/Context;Ljava/lang/Class;)V");
  if (!intent_ctor)
    return 0;
  jclass activity_type = (*e)->GetObjectClass(e, activity);
  if (!activity_type)
    return 0;
  jobject intent =
      (*e)->NewObject(e, intent_type, intent_ctor, app, activity_type);
  if (!intent || (*e)->ExceptionCheck(e))
    return 0;
  jmethodID action =
      (*e)->GetMethodID(e, intent_type, "setAction",
                        "(Ljava/lang/String;)Landroid/content/Intent;");
  if (!action)
    return 0;
  jstring act = (*e)->NewStringUTF(e, "android.intent.action.MAIN");
  if (!act)
    return 0;
  (*e)->CallObjectMethod(e, intent, action, act);
  if ((*e)->ExceptionCheck(e))
    return 0;
  jmethodID cat =
      (*e)->GetMethodID(e, intent_type, "addCategory",
                        "(Ljava/lang/String;)Landroid/content/Intent;");
  if (!cat)
    return 0;
  jstring launcher = (*e)->NewStringUTF(e, "android.intent.category.LAUNCHER");
  if (!launcher)
    return 0;
  (*e)->CallObjectMethod(e, intent, cat, launcher);
  if ((*e)->ExceptionCheck(e))
    return 0;
  if (launch) intent = launch;
  jmethodID outer = (*e)->GetMethodID(e, c, "setOuterContext",
                                      "(Landroid/content/Context;)V");
  if (!outer)
    return 0;
  (*e)->CallVoidMethod(e, base, outer, activity);
  if ((*e)->ExceptionCheck(e))
    return 0;
  jclass ac = (*e)->FindClass(e, "android/app/Activity");
  if (!ac)
    return 0;
  jmethodID attach = (*e)->GetMethodID(
      e, ac, "attach",
      "(Landroid/content/Context;Landroid/app/ActivityThread;Landroid/app/"
      "Instrumentation;Landroid/os/IBinder;ILandroid/app/Application;Landroid/"
      "content/Intent;Landroid/content/pm/ActivityInfo;Ljava/lang/"
      "CharSequence;Landroid/app/Activity;Ljava/lang/String;Landroid/app/"
      "Activity$NonConfigurationInstances;Landroid/content/res/"
      "Configuration;Ljava/lang/String;Lcom/android/internal/app/"
      "IVoiceInteractor;Landroid/view/Window;Landroid/view/"
      "ViewRootImpl$ActivityConfigCallback;Landroid/os/IBinder;Landroid/os/"
      "IBinder;)V");
  if (!attach)
    return 0;
  (*e)->CallVoidMethod(e, activity, attach, base, thread, inst, token, (jint)1,
                       app, intent, info, title, NULL, NULL, NULL, conf, NULL,
                       NULL, NULL, NULL, NULL, NULL);
  if ((*e)->ExceptionCheck(e))
    return 0;
  jmethodID window =
      (*e)->GetMethodID(e, ac, "getWindow", "()Landroid/view/Window;");
  if (!window)
    return 0;
  jobject win = (*e)->CallObjectMethod(e, activity, window);
  if (!win || (*e)->ExceptionCheck(e))
    return 0;
  jclass phone = (*e)->FindClass(e, "com/android/internal/policy/PhoneWindow");
  if (!phone || !(*e)->IsInstanceOf(e, win, phone))
    return 0;
  jmethodID get = (*e)->GetMethodID(e, phone, "getCallback",
                                    "()Landroid/view/Window$Callback;");
  if (!get)
    return 0;
  jobject callback = (*e)->CallObjectMethod(e, win, get);
  if (!callback || (*e)->ExceptionCheck(e) ||
      !(*e)->IsSameObject(e, activity, callback))
    return 0;
  const char linked[] = "AXE_ACTIVITY_ATTACH_OK\n";
  write(1, linked, sizeof linked - 1);
  jmethodID initial = (*e)->GetMethodID(e, ac, "setTheme", "(I)V");
  if (!initial)
    return 0;
  (*e)->CallVoidMethod(e, activity, initial, (jint)(game ? game->theme : twofas ? 0x7f1302bc : 0x7f1402ba));
  if ((*e)->ExceptionCheck(e))
    return 0;
  jmethodID color =
      (*e)->GetStaticMethodID(e, registry_class, "taskColor", "()I");
  if (!color)
    return 0;
  jint primary = (*e)->CallStaticIntMethod(e, registry_class, color);
  if ((*e)->ExceptionCheck(e) || ((uint32_t)primary >> 24) != 255)
    return 0;
  const char themed[] = "AXE_ACTIVITY_THEME_OK\n";
  write(1, themed, sizeof themed - 1);
  if (!twofas && !game) {
    jmethodID layout = (*e)->GetStaticMethodID(e, registry_class, "checkLayout",
                                               "(Ljava/lang/Object;)Z");
    if (!layout)
      return 0;
    if (!(*e)->CallStaticBooleanMethod(e, registry_class, layout, activity) ||
        (*e)->ExceptionCheck(e))
      return 0;
    const char parsed[] = "AXE_LAYOUT_XML_OK\n";
    write(1, parsed, sizeof parsed - 1);
  }
  jmethodID canvas =
      (*e)->GetStaticMethodID(e, registry_class, "checkCanvas", "()Z");
  if (!canvas)
    return 0;
  if (!(*e)->CallStaticBooleanMethod(e, registry_class, canvas) ||
      (*e)->ExceptionCheck(e))
    return 0;
  const char drawn[] = "AXE_CANVAS_OK\n";
  write(1, drawn, sizeof drawn - 1);
  jmethodID input =
      (*e)->GetStaticMethodID(e, registry_class, "checkInput", "()Z");
  if (!input)
    return 0;
  if (!(*e)->CallStaticBooleanMethod(e, registry_class, input) ||
      (*e)->ExceptionCheck(e))
    return 0;
  const char inputs[] = "AXE_INPUT_EVENTS_OK\n";
  write(1, inputs, sizeof inputs - 1);
  if (!twofas && !game) {
    jmethodID vector_drawable = (*e)->GetStaticMethodID(
        e, registry_class, "checkDrawable", "(Ljava/lang/Object;)Z");
    if (!vector_drawable)
      return 0;
    if (!(*e)->CallStaticBooleanMethod(e, registry_class, vector_drawable,
                                       activity) ||
        (*e)->ExceptionCheck(e))
      return 0;
    const char drawable[] = "AXE_DRAWABLE_OK\n";
    write(1, drawable, sizeof drawable - 1);
  }
  jmethodID display_check = (*e)->GetStaticMethodID(
      e, registry_class, "checkDisplay", "(Ljava/lang/Object;)Z");
  if (!display_check)
    return 0;
  if (!(*e)->CallStaticBooleanMethod(e, registry_class, display_check,
                                     activity) ||
      (*e)->ExceptionCheck(e))
    return 0;
  const char measured[] = "AXE_DISPLAY_OK 360x640 160dpi\n";
  write(1, measured, sizeof measured - 1);
  jmethodID font_check =
      (*e)->GetStaticMethodID(e, registry_class, "loadFonts", "()Z");
  if (!font_check)
    return 0;
  if (!(*e)->CallStaticBooleanMethod(e, registry_class, font_check) ||
      (*e)->ExceptionCheck(e))
    return 0;
  const char font_marker[] = "AXE_FONTS_OK\n";
  write(1, font_marker, sizeof font_marker - 1);
  jclass instr = (*e)->GetObjectClass(e, inst);
  if (!instr)
    return 0;
  jmethodID create_activity =
      (*e)->GetMethodID(e, instr, "callActivityOnCreate",
                        "(Landroid/app/Activity;Landroid/os/Bundle;)V");
  if (!create_activity)
    return 0;
  (*e)->CallVoidMethod(e, inst, create_activity, activity, NULL);
  if ((*e)->ExceptionCheck(e))
    return 0;
  const char active[] = "AXE_ACTIVITY_CREATE_OK\n";
  write(1, active, sizeof active - 1);
  jmethodID decor_check = (*e)->GetStaticMethodID(
      e, registry_class, "checkDecor", "(Ljava/lang/Object;)Z");
  if (!decor_check)
    return 0;
  if (!(*e)->CallStaticBooleanMethod(e, registry_class, decor_check,
                                     activity) ||
      (*e)->ExceptionCheck(e))
    return 0;
  const char measured_decor[] = "AXE_DECOR_OK 360x640\n";
  write(1, measured_decor, sizeof measured_decor - 1);
  jmethodID render = (*e)->GetStaticMethodID(
      e, registry_class, "render", "(Ljava/lang/Object;)Ljava/nio/ByteBuffer;");
  if (!render)
    return 0;
  jobject bytes =
      (*e)->CallStaticObjectMethod(e, registry_class, render, activity);
  if (!bytes || (*e)->ExceptionCheck(e))
    return 0;
  if ((*e)->GetDirectBufferCapacity(e, bytes) != 360 * 640 * 4)
    return 0;
  const uint32_t *rgba = (*e)->GetDirectBufferAddress(e, bytes);
  if (!rgba)
    return 0;
  int other = 0;
  for (int i = 1; i < 360 * 640; i++)
    if (rgba[i] != rgba[0])
      other++;
  if (!other && !twofas && !game)
    return 0;
  if (other) {
    const char drawn_frame[] = "AXE_FRAME_OK\n";
    write(1, drawn_frame, sizeof drawn_frame - 1);
  }
  extern char *getenv(const char *);
  if (getenv("AXE_FRAME_FD")) {
    if (!twofas && !game) {
      // R8 merges VaultRepository with androidx.core.util.AtomicFile in
      // the pinned release. Verify the encrypted repository before onStart.
      jclass main = (*e)->GetObjectClass(e, activity);
      if (!main)
        return 0;
      jfieldID manager =
          (*e)->GetFieldID(e, main, "_vaultManager",
                           "Lcom/beemdevelopment/aegis/vault/VaultManager;");
      if (!manager)
        return 0;
      jobject service = (*e)->GetObjectField(e, activity, manager);
      if (!service)
        return 0;
      jclass vault_manager = (*e)->GetObjectClass(e, service);
      if (!vault_manager)
        return 0;
      jmethodID load_file = (*e)->GetMethodID(
          e, vault_manager, "loadFrom",
          "(Lcom/beemdevelopment/aegis/vault/VaultFile;Lcom/beemdevelopment/"
          "aegis/vault/VaultFileCredentials;)Landroidx/core/util/AtomicFile;");
      if (!load_file)
        return 0;
      jobject repo = (*e)->CallObjectMethod(e, service, load_file, synthetic_file,
                                            synthetic_key);
      if (!repo || (*e)->ExceptionCheck(e))
        return 0;
      jclass repository = (*e)->GetObjectClass(e, repo);
      if (!repository)
        return 0;
      jmethodID encrypted =
          (*e)->GetMethodID(e, repository, "isEncryptionEnabled", "()Z");
      if (!encrypted)
        return 0;
      if (!(*e)->CallBooleanMethod(e, repo, encrypted) || (*e)->ExceptionCheck(e))
        return 0;
      const char loaded[] = "AXE_WINDOW_REPOSITORY_OK\n";
      write(1, loaded, sizeof loaded - 1);
    }
    jmethodID start = (*e)->GetMethodID(e, instr, "callActivityOnStart",
                                        "(Landroid/app/Activity;)V");
    if (!start)
      return 0;
    if (twofas || game) {
      jmethodID perform = (*e)->GetMethodID(e, ac, "performStart", "(Ljava/lang/String;)V");
      if (!perform) return 0;
      jstring reason = (*e)->NewStringUTF(e, "AXE");
      if (!reason) return 0;
      (*e)->CallVoidMethod(e, activity, perform, reason);
    } else {
      (*e)->CallVoidMethod(e, inst, start, activity);
    }
    if ((*e)->ExceptionCheck(e))
      return 0;
    const char started[] = "AXE_WINDOW_STARTED\n";
    write(1, started, sizeof started - 1);
    jmethodID resume = (*e)->GetMethodID(e, instr, "callActivityOnResume",
                                         "(Landroid/app/Activity;)V");
    if (!resume)
      return 0;
    if (twofas || game) {
      jmethodID perform = (*e)->GetMethodID(e, ac, "performResume", "(ZLjava/lang/String;)V");
      if (!perform) return 0;
      jstring reason = (*e)->NewStringUTF(e, "AXE");
      if (!reason) return 0;
      (*e)->CallVoidMethod(e, activity, perform, JNI_FALSE, reason);
    } else {
      (*e)->CallVoidMethod(e, inst, resume, activity);
    }
    if ((*e)->ExceptionCheck(e))
      return 0;
    const char resumed[] = "AXE_WINDOW_RESUMED\n";
    write(1, resumed, sizeof resumed - 1);

    if (twofas && !launch) {
      jmethodID next = (*e)->GetStaticMethodID(e, registry_class, "nextActivity",
          "(Ljava/lang/Object;Ljava/lang/Object;)[Ljava/lang/Object;");
      if (!next) return 0;
      jobjectArray pair = (*e)->CallStaticObjectMethod(e, registry_class, next, activity, inst);
      if (!pair || (*e)->ExceptionCheck(e)) return 0;
      jobject target = (*e)->GetObjectArrayElement(e, pair, 0);
      jobject request = (*e)->GetObjectArrayElement(e, pair, 1);
      if (!target || !request || (*e)->ExceptionCheck(e)) return 0;
      const char changed[] = "AXE_ACTIVITY_TRANSITION_OK\n";
      write(1, changed, sizeof changed - 1);
      return attach_activity(e, thread, app, target, NULL, NULL, request);
    }
    if (game) {
      jmethodID surface = (*e)->GetStaticMethodID(e,registry_class,"attachGameSurface","()V");
      if(!surface)return 0;
      (*e)->CallStaticVoidMethod(e,registry_class,surface);
      if((*e)->ExceptionCheck(e))return 0;
    }
    const char marker[] = "AXE_WINDOW_OPEN\n";
    write(1, marker, sizeof marker - 1);
    jmethodID dispatch = (*e)->GetStaticMethodID(e, registry_class, "dispatch",
                                                 "(Ljava/lang/Object;III)Z");
    if (!dispatch)
      return 0;
    jmethodID pump = (*e)->GetStaticMethodID(e, registry_class, "pump", "()V");
    if (!pump)
      return 0;
    jmethodID take_toast =
        (*e)->GetStaticMethodID(e, registry_class, "takeToast", "()[B");
    if (!take_toast)
      return 0;
    int first_frame = 1;
    while (1) {
      int32_t event[3];
      for (size_t n = 0; n < sizeof event;) {
        ssize_t r = read(0, (char *)event + n, sizeof event - n);
        if (r <= 0)
          return 0;
        n += r;
      }
      if (event[0] == 6)
        break;
      if (event[0] == 7) {
        jmethodID test = (*e)->GetStaticMethodID(e, registry_class, "testToast",
                                                 "(Ljava/lang/Object;)V");
        if (!test)
          return 0;
        (*e)->CallStaticVoidMethod(e, registry_class, test, activity);
        if ((*e)->ExceptionCheck(e))
          return 0;
        continue;
      }
      if (event[0] != 1) {
        jboolean consumed =
            (*e)->CallStaticBooleanMethod(e, registry_class, dispatch, activity,
                                          event[0], event[1], event[2]);
        if ((*e)->ExceptionCheck(e))
          return 0;
        if (consumed) {
          const char ok[] = "AXE_WINDOW_EVENT_OK\n";
          write(1, ok, sizeof ok - 1);
        }
        continue;
      }
      (*e)->CallStaticVoidMethod(e, registry_class, pump);
      if ((*e)->ExceptionCheck(e))
        return 0;
      if (!(*e)->CallStaticBooleanMethod(e, registry_class, decor_check,
                                         activity) ||
          (*e)->ExceptionCheck(e))
        return 0;
      jbyteArray toast =
          (*e)->CallStaticObjectMethod(e, registry_class, take_toast);
      if ((*e)->ExceptionCheck(e))
        return 0;
      if (toast) {
        jbyte packet[256];
        if ((*e)->GetArrayLength(e, toast) != sizeof packet)
          return 0;
        (*e)->GetByteArrayRegion(e, toast, 0, sizeof packet, packet);
        (*e)->DeleteLocalRef(e, toast);
        if ((*e)->ExceptionCheck(e))
          return 0;
        for (size_t done = 0; done < sizeof packet;) {
          ssize_t n = write(4, packet + done, sizeof packet - done);
          if (n <= 0)
            return 0;
          done += n;
        }
        const char notice[] = "AXE_TOAST_SENT\n";
        write(1, notice, sizeof notice - 1);
      }
      jobject redraw =
          (*e)->CallStaticObjectMethod(e, registry_class, render, activity);
      if (!redraw || (*e)->ExceptionCheck(e) ||
          !(*e)->IsSameObject(e, redraw, bytes))
        return 0;
      (*e)->DeleteLocalRef(e, redraw);
      if (game) {
        extern void copy_egl(uint32_t *);
        copy_egl((uint32_t *)rgba);
      }
      for (size_t n = 0; n < 360 * 640 * 4;) {
        ssize_t r = write(3, (const char *)rgba + n, 360 * 640 * 4 - n);
        if (r <= 0)
          return 0;
        n += r;
      }
      if (first_frame && twofas) {
        int varied = 0;
        for (int i = 1; i < 360 * 640; i++)
          if (rgba[i] != rgba[0]) { varied = 1; break; }
        if (!varied) continue;
      }
      if (first_frame) {
        first_frame = 0;
        const char sent[] = "AXE_WINDOW_SENT\n";
        write(1, sent, sizeof sent - 1);
      }
    }
    jmethodID pause_activity = (*e)->GetMethodID(
        e, instr, "callActivityOnPause", "(Landroid/app/Activity;)V");
    if (!pause_activity)
      return 0;
    (*e)->CallVoidMethod(e, inst, pause_activity, activity);
    if ((*e)->ExceptionCheck(e))
      return 0;
    jmethodID stop_activity = (*e)->GetMethodID(e, instr, "callActivityOnStop",
                                                "(Landroid/app/Activity;)V");
    if (!stop_activity)
      return 0;
    (*e)->CallVoidMethod(e, inst, stop_activity, activity);
    if ((*e)->ExceptionCheck(e))
      return 0;
    jmethodID destroy = (*e)->GetMethodID(e, instr, "callActivityOnDestroy",
                                          "(Landroid/app/Activity;)V");
    if (!destroy)
      return 0;
    (*e)->CallVoidMethod(e, inst, destroy, activity);
    if ((*e)->ExceptionCheck(e))
      return 0;
    if (twofas && !save_profile(e)) return 0;
    const char closed[] = "AXE_WINDOW_CLOSED\n";
    write(1, closed, sizeof closed - 1);
  }
  return 1;
}
