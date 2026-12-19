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
                           jobject activity) {
  jclass appclass = (*e)->GetObjectClass(e, app);
  if (!appclass)
    return 0;
  jmethodID resource =
      (*e)->GetMethodID(e, appclass, "getString", "(I)Ljava/lang/String;");
  if (!resource)
    return 0;
  jstring title = (*e)->CallObjectMethod(e, app, resource, (jint)0x7f130030);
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
      !set_int_field(e, application_type, application, "theme", 0x7f1402ba))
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
                        "com.beemdevelopment.aegis.ui.MainActivity") ||
      !set_string_field(e, i, info, "packageName", "com.beemdevelopment.aegis"))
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
  (*e)->CallVoidMethod(e, activity, initial, (jint)0x7f1402ba);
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
  jmethodID layout = (*e)->GetStaticMethodID(e, registry_class, "checkLayout",
                                             "(Ljava/lang/Object;)Z");
  if (!layout)
    return 0;
  if (!(*e)->CallStaticBooleanMethod(e, registry_class, layout, activity) ||
      (*e)->ExceptionCheck(e))
    return 0;
  const char parsed[] = "AXE_LAYOUT_XML_OK\n";
  write(1, parsed, sizeof parsed - 1);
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
  return 1;
}
