// Android 14 x86_64 private ABI for the pinned SDK libandroidfw only.
// The library constructs and destroys all C++ objects in aligned storage.
typedef struct {
  _Alignas(16) unsigned char storage[512];
} AxManager;
typedef struct {
  const char *data;
} AxString8;
typedef struct {
  uint16_t size;
  uint8_t reserved, type;
  uint32_t data;
} AxValue;
typedef struct {
  const uint16_t *package;
  size_t package_len;
  const uint16_t *type;
  const char *type8;
  size_t type_len;
  const uint16_t *entry;
  const char *entry8;
  size_t entry_len;
} AxResourceName;
extern void ax_init(AxManager *) __asm__("_ZN7android12AssetManagerC1Ev");
extern void ax_finish(AxManager *) __asm__("_ZN7android12AssetManagerD1Ev");
extern void ax_path(AxString8 *,
                    const char *) __asm__("_ZN7android7String8C1EPKc");
extern void ax_release(AxString8 *) __asm__("_ZN7android7String8D1Ev");
extern bool ax_add(
    AxManager *, const AxString8 *, int32_t *, bool,
    bool) __asm__("_ZN7android12AssetManager12addAssetPathERKNS_7String8EPibb");
extern const void *
ax_resources(const AxManager *,
             bool) __asm__("_ZNK7android12AssetManager12getResourcesEb");
extern uint32_t ax_identifier(
    const void *, const uint16_t *, size_t, const uint16_t *, size_t,
    const uint16_t *, size_t,
    uint32_t
        *) __asm__("_ZNK7android8ResTable17identifierForNameEPKDsmS2_mS2_mPj");
extern bool ax_name(const void *, uint32_t, bool, AxResourceName *) __asm__(
    "_ZNK7android8ResTable15getResourceNameEjbPNS0_13resource_nameE");
extern long ax_value(const void *, uint32_t, AxValue *, bool, uint16_t,
                     uint32_t *,
                     void *) __asm__("_ZNK7android8ResTable11getResourceEjPNS_"
                                     "9Res_valueEbtPjPNS_15ResTable_configE");
static int lookup_id(const void *table, const uint16_t *name, size_t n,
                     uint32_t expected, JNIEnv *e, jobject apk, jmethodID fetch,
                     const char *want) {
  uint32_t id = ax_identifier(table, name, n, NULL, 0, NULL, 0, NULL);
  if (id != expected)
    return 0;
  AxResourceName r = {0};
  if (!ax_name(table, id, false, &r) || !r.package || !r.entry || !r.type)
    return 0;
  if (r.package_len > n || r.type_len > n || r.entry_len > n ||
      r.package_len + r.type_len + r.entry_len + 2 != n)
    return 0;
  if (__builtin_memcmp(name, r.package, r.package_len * 2) ||
      __builtin_memcmp(name + r.package_len + 1, r.type, r.type_len * 2) ||
      __builtin_memcmp(name + n - r.entry_len, r.entry, r.entry_len * 2))
    return 0;
  AxValue v = {0};
  if (ax_value(table, id, &v, false, 0, NULL, NULL) != 0 || v.type != 3 ||
      v.size != 8)
    return 0;
  jstring result = (*e)->CallObjectMethod(e, apk, fetch, (jint)v.data);
  if (!result || (*e)->ExceptionCheck(e))
    return 0;
  jclass str = (*e)->FindClass(e, "java/lang/String");
  if (!str || !(*e)->IsInstanceOf(e, result, str))
    return 0;
  const char *u = (*e)->GetStringUTFChars(e, result, NULL);
  if (!u)
    return 0;
  int ok = !__builtin_strcmp(u, want);
  (*e)->ReleaseStringUTFChars(e, result, u);
  return ok;
}
extern const void *
ax_block(const void *,
         size_t) __asm__("_ZNK7android8ResTable19getTableStringBlockEm");
extern size_t
ax_size(const void *) __asm__("_ZNK7android13ResStringPool4sizeEv");
extern size_t
ax_styles(const void *) __asm__("_ZNK7android13ResStringPool10styleCountEv");
// Android 14 x86_64 base::expected<u16string_view, NullOrIOError>.
typedef struct {
  uint64_t reserved;
  const uint16_t *text;
  size_t len;
  uint32_t error;
} AxText;
extern AxText ax_text(const void *,
                      size_t) __asm__("_ZNK7android13ResStringPool8stringAtEm");
static const char *paths[] = {"/system/app/Aegis/Aegis.apk",
                              "/system/framework/framework-res.apk"};
// These handles are private to the single-threaded JNI probe. A closed
// slot is never reused. No paths or native addresses supplied by a user
// are accepted.
typedef struct {
  AxManager mgr;
  const void *table, *pool;
  atomic_int state;
} AxApk;
static AxApk apks[3];
static AxApk *asset(JNIEnv *e, jlong id) {
  if (id < 1 || id > 3 || atomic_load(&apks[id - 1].state) != 2) {
    exception(e, "java/lang/IllegalStateException", "Asset handle unavailable");
    return NULL;
  }
  return apks + id - 1;
}
static jlong load_apk(JNIEnv *e, jclass c, jint format, jstring path,
                      jint flags, jobject provider) {
  if (!path || format != 0 || provider)
    goto error;
  const char *utf = (*e)->GetStringUTFChars(e, path, NULL);
  if (!utf)
    return 0;
  int i = 0;
  while (i < 2 && __builtin_strcmp(utf, paths[i]))
    i++;
  (*e)->ReleaseStringUTFChars(e, path, utf);
  if (i == 2 || (flags != i && !(i == 0 && flags == 16)))
    goto error;
  if (i == 0 && atomic_load(&apks[0].state) == 3)
    i = 2;
  AxApk *a = apks + i;
  int expected = 0;
  if (!atomic_compare_exchange_strong(&a->state, &expected, 1))
    goto error;
  ax_init(&a->mgr);
  AxString8 p;
  ax_path(&p, paths[i % 2]);
  int32_t cookie = 0;
  int ok = ax_add(&a->mgr, &p, &cookie, false, i == 1);
  ax_release(&p);
  if (ok && cookie == 1 && (a->table = ax_resources(&a->mgr, false)) &&
      (a->pool = ax_block(a->table, 0))) {
    atomic_store(&a->state, 2);
    return i + 1;
  }
  ax_finish(&a->mgr);
  atomic_store(&a->state, 3);
error:
  exception(e, "java/io/IOException", "Cannot load AXE resource table");
  return 0;
}
static void close_apk(JNIEnv *e, jclass c, jlong id) {
  AxApk *a = asset(e, id);
  if (a && atomic_exchange(&a->state, 3) == 2)
    ax_finish(&a->mgr);
}
static jlong block(JNIEnv *e, jclass c, jlong id) {
  return asset(e, id) ? id : 0;
}
static jstring debug_name(JNIEnv *e, jclass c, jlong id) {
  return asset(e, id) ? (*e)->NewStringUTF(e, paths[(id - 1) % 2]) : NULL;
}
static const void *xml_pool(JNIEnv *, jlong);
static const void *resource_pool(JNIEnv *e, jlong id) {
  if (id >= 100)
    return xml_pool(e, id);
  AxApk *a = asset(e, id);
  return a ? a->pool : NULL;
}
static jint pool_size(JNIEnv *e, jclass c, jlong id) {
  const void *a = resource_pool(e, id);
  return a ? (jint)ax_size(a) : 0;
}
static jstring pool_string(JNIEnv *e, jclass c, jlong id, jint index) {
  const void *a = resource_pool(e, id);
  if (!a)
    return NULL;
  if (index < 0 || (size_t)index >= ax_size(a)) {
    exception(e, "java/lang/IndexOutOfBoundsException", "Invalid string index");
    return NULL;
  }
  AxText value = ax_text(a, index);
  if (value.error || !value.text || value.len > 0x7fffffff)
    return NULL;
  return (*e)->NewString(e, value.text, value.len);
}
static jintArray pool_style(JNIEnv *e, jclass c, jlong id, jint index) {
  const void *a = resource_pool(e, id);
  if (a && (size_t)index < ax_styles(a))
    exception(e, "java/lang/UnsupportedOperationException",
              "Styled strings unavailable");
  return NULL;
}
extern bool
ax_uptodate(AxManager *) __asm__("_ZN7android12AssetManager10isUpToDateEv");
static jboolean current_apk(jlong id) {
  return id >= 1 && id <= 3 && atomic_load(&apks[id - 1].state) == 2 &&
         ax_uptodate(&apks[id - 1].mgr);
}
static int register_assets(JNIEnv *e) {
  JNINativeMethod defs[] = {
      {"nativeIsUpToDate", "(J)Z", current_apk},
      {"nativeLoad",
       "(ILjava/lang/String;ILandroid/content/res/loader/AssetsProvider;)J",
       load_apk},
      {"nativeGetStringBlock", "(J)J", block},
      {"nativeGetAssetPath", "(J)Ljava/lang/String;", debug_name},
      {"nativeGetDebugName", "(J)Ljava/lang/String;", debug_name},
      {"nativeDestroy", "(J)V", close_apk}};
  jclass a = (*e)->FindClass(e, "android/content/res/ApkAssets");
  if (!a || (*e)->RegisterNatives(e, a, defs, 6) != JNI_OK)
    return 0;
  JNINativeMethod pool[] = {
      {"nativeGetSize", "(J)I", pool_size},
      {"nativeGetString", "(JI)Ljava/lang/String;", pool_string},
      {"nativeGetStyle", "(JI)[I", pool_style}};
  jclass s = (*e)->FindClass(e, "android/content/res/StringBlock");
  return s && (*e)->RegisterNatives(e, s, pool, 3) == JNI_OK;
}
extern uint64_t atrace_get_enabled_tags(void);
static jlong trace_tags(void) { return atrace_get_enabled_tags(); }
static int register_trace(JNIEnv *e) {
  JNINativeMethod def = {"nativeGetEnabledTags", "()J", trace_tags};
  jclass c = (*e)->FindClass(e, "android/os/Trace");
  return c && (*e)->RegisterNatives(e, c, &def, 1) == JNI_OK;
}

enum { SYSTEM_MANAGER = 10, MAX_MANAGERS = 16 };
static AxManager managers[MAX_MANAGERS];
static atomic_int manager_state[MAX_MANAGERS], next_manager;
static int valid_manager(jlong id, int state) {
  return id >= SYSTEM_MANAGER && id < SYSTEM_MANAGER + MAX_MANAGERS &&
         atomic_load(&manager_state[id - SYSTEM_MANAGER]) == state;
}
static jlong new_manager(JNIEnv *e, jclass c) {
  int slot = atomic_fetch_add(&next_manager, 1);
  if (slot >= MAX_MANAGERS) {
    exception(e, "java/lang/UnsupportedOperationException",
              "Asset manager limit");
    return 0;
  }
  ax_init(&managers[slot]);
  atomic_store(&manager_state[slot], 1);
  return SYSTEM_MANAGER + slot;
}
static void destroy_manager(JNIEnv *e, jclass c, jlong id) {
  if (!valid_manager(id, 1) && !valid_manager(id, 2)) {
    exception(e, "java/lang/IllegalStateException", "Invalid asset manager");
    return;
  }
  if (atomic_exchange(&manager_state[id - SYSTEM_MANAGER], 3) != 3)
    ax_finish(&managers[id - SYSTEM_MANAGER]);
}
static void set_assets(JNIEnv *e, jclass c, jlong id, jobjectArray array,
                       jboolean invalidate) {
  if (!valid_manager(id, 1) || !array || invalidate)
    goto unsupported;
  jsize count = (*e)->GetArrayLength(e, array);
  if (count < 1 || count > 2)
    goto unsupported;
  AxManager *manager = &managers[id - SYSTEM_MANAGER];
  for (int i = 0; i < count; i++) {
    jobject apk = (*e)->GetObjectArrayElement(e, array, i);
    if (!apk)
      goto unsupported;
    jclass cls = (*e)->GetObjectClass(e, apk);
    if (!cls)
      return;
    jfieldID field = (*e)->GetFieldID(e, cls, "mNativePtr", "J");
    if (!field)
      return;
    jlong token = (*e)->GetLongField(e, apk, field);
    if (token != i + 2 || !asset(e, token))
      goto unsupported;
    AxString8 p;
    ax_path(&p, paths[1 - i]);
    int32_t cookie = 0;
    int ok = ax_add(manager, &p, &cookie, false, i == 0);
    ax_release(&p);
    if (!ok || cookie != i + 1)
      goto unsupported;
  }
  if (ax_resources(manager, false)) {
    atomic_store(&manager_state[id - SYSTEM_MANAGER], 2);
    if (id == SYSTEM_MANAGER) {
      const char done[] = "AXE_SYSTEM_ASSETS_OK\n";
      write(1, done, sizeof done - 1);
    }
    return;
  }
unsupported:
  if (!(*e)->ExceptionCheck(e))
    exception(e, "java/lang/UnsupportedOperationException",
              "Unsupported asset set");
}
typedef struct {
  uint32_t size;
  uint16_t mcc, mnc;
  char language[2], country[2];
  uint8_t orientation, touchscreen;
  uint16_t density;
  uint8_t keyboard, navigation, input_flags, gender;
  uint16_t width, height, sdk, minor;
  uint8_t layout, mode;
  uint16_t smallest_dp, width_dp, height_dp;
  char script[4], variant[8];
  uint8_t layout2, color;
  uint16_t reserved;
  bool script_computed;
  char numbering[8];
} AxConfig;
_Static_assert(sizeof(AxConfig) == 64, "Android 14 ResTable_config");
extern void ax_config(AxManager *, const AxConfig *, const char *) __asm__(
    "_ZN7android12AssetManager16setConfigurationERKNS_15ResTable_configEPKc");
static void configure(JNIEnv *e, jclass c, jlong id, jint mcc, jint mnc,
                      jstring locale, jint orientation, jint touch,
                      jint density, jint keyboard, jint hidden, jint navigation,
                      jint width, jint height, jint smallest_dp, jint width_dp,
                      jint height_dp, jint layout, jint mode, jint color,
                      jint gender, jint sdk) {
  if (!valid_manager(id, 2)) {
    exception(e, "java/lang/IllegalStateException",
              "System resources not ready");
    return;
  }
  AxConfig v = {.size = sizeof v,
                .mcc = mcc,
                .mnc = mnc,
                .orientation = orientation,
                .touchscreen = touch,
                .density = density,
                .keyboard = keyboard,
                .navigation = navigation,
                .input_flags = hidden,
                .gender = gender,
                .width = width,
                .height = height,
                .sdk = sdk,
                .layout = layout,
                .mode = mode,
                .smallest_dp = smallest_dp,
                .width_dp = width_dp,
                .height_dp = height_dp,
                .layout2 = (layout >> 8) & 3,
                .color = color};
  const char *s = locale ? (*e)->GetStringUTFChars(e, locale, NULL) : NULL;
  if (locale && !s)
    return;
  ax_config(&managers[id - SYSTEM_MANAGER], &v, s);
  if (s)
    (*e)->ReleaseStringUTFChars(e, locale, s);
}
extern int32_t
ax_cookie(const void *,
          size_t) __asm__("_ZNK7android8ResTable14getTableCookieEm");
extern long
ax_resolve(const void *, AxValue *, long, uint32_t *, uint32_t *,
           AxConfig *) __asm__("_ZNK7android8ResTable16resolveReferenceEPNS_"
                               "9Res_valueElPjS3_PNS_15ResTable_configE");
static int set_int_field(JNIEnv *, jclass, jobject, const char *, jint);
static jint get_value(JNIEnv *e, jclass c, jlong id, jint resid, jshort density,
                      jobject output, jboolean resolve) {
  if (!valid_manager(id, 2) || !output)
    return -1;
  const void *t = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!t)
    return -1;
  AxConfig config = {0};
  AxValue value = {0};
  uint32_t flags = 0, final = resid;
  long block = ax_value(t, resid, &value, false, density, &flags, &config);
  if (block < 0)
    return -1;
  if (resolve)
    block = ax_resolve(t, &value, block, &final, &flags, &config);
  if (block < 0)
    return -1;
  int32_t cookie = ax_cookie(t, block);
  jclass type = (*e)->GetObjectClass(e, output);
  if (!type)
    return -1;
  if (!set_int_field(e, type, output, "type", value.type) ||
      !set_int_field(e, type, output, "data", value.data) ||
      !set_int_field(e, type, output, "assetCookie", cookie) ||
      !set_int_field(e, type, output, "resourceId", final) ||
      !set_int_field(e, type, output, "changingConfigurations", flags) ||
      !set_int_field(e, type, output, "density", config.density))
    return -1;
  return cookie;
}

typedef struct {
  _Alignas(16) unsigned char storage[4096];
} AxTheme;
extern void
ax_theme_init(AxTheme *,
              const void *) __asm__("_ZN7android8ResTable5ThemeC1ERKS0_");
extern void
ax_theme_destroy(AxTheme *) __asm__("_ZN7android8ResTable5ThemeD1Ev");
extern int ax_apply(AxTheme *, uint32_t,
                    bool) __asm__("_ZN7android8ResTable5Theme10applyStyleEjb");
extern int
ax_copy(AxTheme *,
        const AxTheme *) __asm__("_ZN7android8ResTable5Theme5setToERKS1_");
extern long ax_attr(const AxTheme *, uint32_t, AxValue *, uint32_t *) __asm__(
    "_ZNK7android8ResTable5Theme12getAttributeEjPNS_9Res_valueEPj");
extern long ax_attr_resolve(
    const AxTheme *, AxValue *, long, uint32_t *, uint32_t *,
    AxConfig *) __asm__("_ZNK7android8ResTable5Theme25resolveAttributeReference"
                        "EPNS_9Res_valueElPjS4_PNS_15ResTable_configE");
extern uint32_t ax_changes(const AxTheme *) __asm__(
    "_ZNK7android8ResTable5Theme25getChangingConfigurationsEv");
// Single-use handles avoid passing a raw Theme pointer from Java. Each
// finalizer destroys the original libandroidfw object once.
static AxTheme themes[128];
static atomic_int theme_count, next_theme, owner[128];
static void drop_theme(void *p) {
  intptr_t slot = (intptr_t)p;
  if (slot < 1 || slot > 128 || !atomic_exchange(&owner[slot - 1], 0))
    return;
  ax_theme_destroy(&themes[slot - 1]);
  atomic_fetch_sub(&theme_count, 1);
}
static AxTheme *lookup_theme(JNIEnv *e, jlong manager, jlong slot) {
  if (slot >= 1 && slot <= 128 && atomic_load(&owner[slot - 1]) == manager &&
      valid_manager(manager, 2))
    return &themes[slot - 1];
  exception(e, "java/lang/IllegalStateException", "Unknown theme");
  return NULL;
}
static void apply_style(JNIEnv *e, jclass c, jlong id, jlong token, jint style,
                        jboolean force) {
  AxTheme *t = lookup_theme(e, id, token);
  if (t && ax_apply(t, style, force) != 0)
    exception(e, "android/content/res/Resources$NotFoundException",
              "Unknown style");
}
static void copy_theme(JNIEnv *e, jclass c, jlong dst, jlong dt, jlong src,
                       jlong st) {
  AxTheme *d = lookup_theme(e, dst, dt);
  if (!d)
    return;
  AxTheme *s = lookup_theme(e, src, st);
  if (s && s != d && ax_copy(d, s) != 0)
    exception(e, "java/lang/IllegalStateException", "Theme copy failed");
}
static void rebase(JNIEnv *e, jclass c, jlong id, jlong token, jintArray styles,
                   jbooleanArray force, jint count) {
  if (!valid_manager(id, 2) || token < 1 || token > 128 ||
      !atomic_load(&owner[token - 1]) || !styles || !force || count < 0 ||
      count > (*e)->GetArrayLength(e, styles) ||
      count > (*e)->GetArrayLength(e, force)) {
    exception(e, "java/lang/IllegalArgumentException", "Invalid theme rebase");
    return;
  }
  AxTheme *t = &themes[token - 1];
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!table) {
    exception(e, "java/lang/IllegalStateException", "Missing resource table");
    return;
  }
  ax_theme_destroy(t);
  ax_theme_init(t, table);
  atomic_store(&owner[token - 1], id);
  for (int i = 0; i < count; i++) {
    jint style;
    jboolean f;
    (*e)->GetIntArrayRegion(e, styles, i, 1, &style);
    if ((*e)->ExceptionCheck(e))
      return;
    (*e)->GetBooleanArrayRegion(e, force, i, 1, &f);
    if ((*e)->ExceptionCheck(e))
      return;
    apply_style(e, c, id, token, style, f);
    if ((*e)->ExceptionCheck(e))
      return;
  }
}
static jint attr(JNIEnv *e, jclass c, jlong id, jlong token, jint key,
                 jobject output, jboolean resolve) {
  AxTheme *t = lookup_theme(e, id, token);
  if (!t || !output)
    return -1;
  AxConfig config = {0};
  AxValue value = {0};
  uint32_t flags = 0, final = 0;
  long block = ax_attr(t, key, &value, &flags);
  if (block < 0)
    return -1;
  if (resolve)
    block = ax_attr_resolve(t, &value, block, &final, &flags, &config);
  if (block < 0)
    return -1;
  int32_t cookie =
      ax_cookie(ax_resources(&managers[id - SYSTEM_MANAGER], false), block);
  jclass type = (*e)->GetObjectClass(e, output);
  if (!type)
    return -1;
  if (!set_int_field(e, type, output, "type", value.type) ||
      !set_int_field(e, type, output, "data", value.data) ||
      !set_int_field(e, type, output, "assetCookie", cookie) ||
      !set_int_field(e, type, output, "resourceId", final) ||
      !set_int_field(e, type, output, "changingConfigurations", flags) ||
      !set_int_field(e, type, output, "density", config.density))
    return -1;
  return cookie;
}
static jint resource_identifier(JNIEnv *e, jclass c, jlong id, jstring name,
                                jstring type, jstring package) {
  if (!name || !valid_manager(id, 2)) return 0;
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!table) return 0;
  jstring parts[] = {name, type, package};
  const jchar *text[3] = {NULL};
  jsize sizes[3] = {0};
  uint32_t result = 0;
  for (int i = 0; i < 3; i++) {
    if (!parts[i]) continue;
    sizes[i] = (*e)->GetStringLength(e, parts[i]);
    if (sizes[i] > 4096) goto done;
    text[i] = (*e)->GetStringChars(e, parts[i], NULL);
    if (!text[i]) goto done;
  }
  result = ax_identifier(table, text[0], sizes[0], text[1], sizes[1], text[2], sizes[2], NULL);
done:
  for (int i = 0; i < 3; i++)
    if (text[i]) (*e)->ReleaseStringChars(e, parts[i], text[i]);
  return result;
}
static jstring resource_package(JNIEnv *e, jclass c, jlong id, jint resid) {
  if (!valid_manager(id, 2)) return NULL;
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  AxResourceName r = {0};
  if (!table || !ax_name(table, resid, false, &r) || !r.package || r.package_len > 65535)
    return NULL;
  return (*e)->NewString(e, r.package, r.package_len);
}
static jstring resource_type(JNIEnv *e, jclass c, jlong id, jint resid) {
  if (!valid_manager(id, 2)) {
    exception(e, "java/lang/IllegalStateException", "Unknown asset manager");
    return NULL;
  }
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  AxResourceName r = {0};
  if (!table || !ax_name(table, resid, false, &r) || !r.type ||
      r.type_len > 65535)
    return NULL;
  return (*e)->NewString(e, r.type, r.type_len);
}
static jstring resource_name(JNIEnv *e, jclass c, jlong id, jint resid) {
  if (!valid_manager(id, 2)) {
    exception(e, "java/lang/IllegalStateException", "Unknown asset manager");
    return NULL;
  }
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  AxResourceName r = {0};
  if (!table || !ax_name(table, resid, false, &r) || !r.package || !r.type ||
      !r.entry)
    return NULL;
  uint16_t name[1024];
  if (r.package_len > 1024 || r.type_len > 1024 || r.entry_len > 1024 ||
      r.package_len + r.type_len + r.entry_len + 2 > 1024)
    return NULL;
  size_t n = r.package_len;
  __builtin_memcpy(name, r.package, n * 2);
  name[n++] = ':';
  __builtin_memcpy(name + n, r.type, r.type_len * 2);
  n += r.type_len;
  name[n++] = '/';
  __builtin_memcpy(name + n, r.entry, r.entry_len * 2);
  n += r.entry_len;
  return (*e)->NewString(e, name, n);
}

typedef struct {
  _Alignas(16) unsigned char storage[1024];
} AxTree;
typedef struct {
  _Alignas(16) unsigned char storage[128];
} AxParser;
extern void ax_tree(AxTree *) __asm__("_ZN7android10ResXMLTreeC1Ev");
extern void ax_tree_done(AxTree *) __asm__("_ZN7android10ResXMLTreeD1Ev");
extern int ax_tree_set(AxTree *, const void *, size_t,
                       bool) __asm__("_ZN7android10ResXMLTree5setToEPKvmb");
extern const void *
ax_strings(const void *) __asm__("_ZNK7android12ResXMLParser10getStringsEv");
extern void ax_parser(AxParser *, const AxTree *) __asm__(
    "_ZN7android12ResXMLParserC1ERKNS_10ResXMLTreeE");
extern void
ax_restart(AxParser *) __asm__("_ZN7android12ResXMLParser7restartEv");
extern void
ax_source(AxParser *,
          uint32_t) __asm__("_ZN7android12ResXMLParser19setSourceResourceIdEj");
extern int ax_next(AxParser *) __asm__("_ZN7android12ResXMLParser4nextEv");
enum { TREE_BASE = 100, PARSER_BASE = 1000, MAX_XML = 128 };
static AxTree trees[MAX_XML];
static AxParser parsers[MAX_XML];
static atomic_int next_tree, next_parser, tree_live[MAX_XML],
    parser_owner[MAX_XML];
static AxTree *xml_tree(JNIEnv *e, jlong id) {
  if (id < TREE_BASE || id >= TREE_BASE + MAX_XML ||
      !atomic_load(&tree_live[id - TREE_BASE])) {
    exception(e, "java/lang/IllegalStateException", "Unknown XML tree");
    return NULL;
  }
  return trees + (id - TREE_BASE);
}
static const void *xml_pool(JNIEnv *e, jlong id) {
  AxTree *tree = xml_tree(e, id);
  return tree ? ax_strings(tree) : NULL;
}
static AxParser *xml_parser(JNIEnv *e, jlong id) {
  if (id < PARSER_BASE || id >= PARSER_BASE + MAX_XML) {
    exception(e, "java/lang/IllegalStateException", "Unknown XML parser");
    return NULL;
  }
  int n = id - PARSER_BASE;
  if (!xml_tree(e, atomic_load(&parser_owner[n])))
    return NULL;
  return parsers + n;
}
// Route Android's AssetManager.open and AssetInputStream to the same pinned
// package as the XML loader.
static jmethodID stream_method(JNIEnv *e, const char *name, const char *type) {
  return (*e)->GetStaticMethodID(e, registry_class, name, type);
}
static jobjectArray asset_list(JNIEnv *e, jclass c, jlong id, jstring name) {
  if (!registry_class || !valid_manager(id, 2) || id == SYSTEM_MANAGER || !name) {
    exception(e, "java/io/IOException", "Invalid package asset manager");
    return NULL;
  }
  jmethodID m = stream_method(e, "listAssets", "(Ljava/lang/String;)[Ljava/lang/String;");
  return m ? (*e)->CallStaticObjectMethod(e, registry_class, m, name) : NULL;
}
static jobject asset_fd(JNIEnv *e, jclass c, jlong id, jstring name, jlongArray range) {
  if (!registry_class || !valid_manager(id, 2) || id == SYSTEM_MANAGER || !name)
    return NULL;
  jmethodID m = stream_method(e, "assetFd", "(Ljava/lang/String;[J)Ljava/lang/Object;");
  return m ? (*e)->CallStaticObjectMethod(e, registry_class, m, name, range) : NULL;
}
// Android 14 HWUI consumes an android::Asset* from AssetInputStream for
// drawable decoding. Use the same libandroidfw manager and authenticated ZIP
// as ResTable. Keep a bounded set of live pointers for JNI stream operations.
typedef struct AxAsset AxAsset;
struct AxAsset {
  const struct {
    void (*destroy)(AxAsset *);
    void (*release)(AxAsset *);
    long (*read)(AxAsset *, void *, size_t);
    long (*seek)(AxAsset *, long, int);
    void *close, *buffer, *incfs_buffer;
    long (*length)(AxAsset *);
    long (*remaining)(AxAsset *);
  } *ops;
};
extern AxAsset *ax_nonasset(AxManager *, int, const char *, int)
    __asm__("_ZN7android12AssetManager12openNonAssetEiPKcNS_5Asset10AccessModeE");
extern AxAsset *ax_open(AxManager *, const char *, int)
    __asm__("_ZN7android12AssetManager4openEPKcNS_5Asset10AccessModeE");
#define AX_STREAM_LIMIT 32
static _Atomic(jlong) live_assets[AX_STREAM_LIMIT];
static _Atomic(jlong) *stream_acquire(JNIEnv *e, jlong h) {
  for (int i = 0; h > 0 && i < AX_STREAM_LIMIT; ++i) {
    jlong expected = h;
    if (atomic_compare_exchange_strong(live_assets+i, &expected, -1))
      return live_assets+i;
  }
  exception(e, "java/io/IOException", "Closed or busy asset");
  return NULL;
}
static jlong stream_nonasset(JNIEnv *e, jclass c, jlong id, jint cookie, jstring name, jint mode) {
  if (!valid_manager(id, 2) || !name || mode < 0 || mode > 3 ||
      cookie < 0 || cookie > 2 || (id == SYSTEM_MANAGER && cookie != 1))
    goto missing;
  const char *path = (*e)->GetStringUTFChars(e, name, NULL);
  if (!path) return 0;
  bool valid = path[0] && path[0] != '/' && (*e)->GetStringUTFLength(e, name) <= 512;
  for (int i = 0; valid && path[i]; ++i)
    if (path[i] == '\\' || (path[i] == '.' && path[i+1] == '.')) valid = false;
  AxAsset *asset = NULL;
  if (valid) {
    AxManager *manager = managers + (id - SYSTEM_MANAGER);
    asset = cookie ? ax_nonasset(manager, cookie, path, mode) : ax_open(manager, path, mode);
  }
  (*e)->ReleaseStringUTFChars(e, name, path);
  if (!asset) goto missing;
  if (asset->ops->length(asset) <= (8 << 20)) {
    for (int i = 0; i < AX_STREAM_LIMIT; ++i) {
      jlong expected = 0;
      if (atomic_compare_exchange_strong(live_assets+i, &expected, (jlong)asset))
        return (jlong)asset;
    }
  }
  asset->ops->release(asset);
  exception(e, "java/io/IOException", "Asset stream limit");
  return 0;
missing:
  exception(e, "java/io/FileNotFoundException", "Missing package asset");
  return 0;
}
static jlong stream_open(JNIEnv *e, jclass c, jlong id, jstring name, jint mode) {
  return stream_nonasset(e,c,id,0,name,mode);
}
static void stream_close(JNIEnv *e, jclass c, jlong h) {
  _Atomic(jlong) *slot = stream_acquire(e,h);
  if (!slot) return;
  AxAsset *asset = (AxAsset *)h;
  asset->ops->release(asset);
  atomic_store(slot,0);
}
static jlong stream_size(JNIEnv *e, jlong h, jboolean remaining) {
  _Atomic(jlong) *slot = stream_acquire(e,h);
  if (!slot) return 0;
  AxAsset *a = (AxAsset *)h;
  jlong n = remaining ? a->ops->remaining(a) : a->ops->length(a);
  atomic_store(slot,h);
  return n;
}
static jlong stream_length(JNIEnv *e, jclass c, jlong h) {
  return stream_size(e,h,JNI_FALSE);
}
static jlong stream_remaining(JNIEnv *e, jclass c, jlong h) {
  return stream_size(e,h,JNI_TRUE);
}
static jlong stream_seek(JNIEnv *e, jclass c, jlong h, jlong offset, jint mode) {
  _Atomic(jlong) *slot = stream_acquire(e,h);
  if (!slot) return -1;
  AxAsset *a = (AxAsset *)h;
  jlong pos = a->ops->seek(a, offset, mode < 0 ? 0 : mode == 0 ? 1 : 2);
  atomic_store(slot,h);
  return pos;
}
static jint stream_byte(JNIEnv *e, jclass c, jlong h) {
  _Atomic(jlong) *slot = stream_acquire(e,h);
  if (!slot) return -1;
  AxAsset *a = (AxAsset *)h;
  unsigned char b;
  int result = a->ops->read(a,&b,1) == 1 ? b : -1;
  atomic_store(slot,h);
  return result;
}
static jint stream_read(JNIEnv *e, jclass c, jlong h, jbyteArray buf, jint off, jint len) {
  if (!buf || off < 0 || len < 0 || off > (*e)->GetArrayLength(e,buf) - len) {
    exception(e, "java/lang/IndexOutOfBoundsException", "Invalid asset buffer");
    return -1;
  }
  if (!len) return 0;
  _Atomic(jlong) *slot = stream_acquire(e,h);
  if (!slot) return -1;
  AxAsset *a = (AxAsset *)h;
  jbyte scratch[4096];
  long n = a->ops->read(a,scratch,len > 4096 ? 4096 : len);
  atomic_store(slot,h);
  if (n < 0) exception(e, "java/io/IOException", "Asset read failed");
  if (n <= 0) return -1;
  (*e)->SetByteArrayRegion(e,buf,off,n,scratch);
  return n;
}
static jlong xml_open(JNIEnv *e, jclass c, jlong id, jint cookie,
                      jstring path) {
  if (!valid_manager(id, 2) || !registry_class || !path || cookie < 1 ||
      cookie > 2) {
    exception(e, "java/io/IOException", "Unknown resource");
    return 0;
  }
  jmethodID read = (*e)->GetStaticMethodID(e, registry_class, "readXml",
                                           "(ILjava/lang/String;)[B");
  if (!read)
    return 0;
  jbyteArray bytes =
      (*e)->CallStaticObjectMethod(e, registry_class, read, cookie, path);
  if (!bytes || (*e)->ExceptionCheck(e))
    return 0;
  jsize len = (*e)->GetArrayLength(e, bytes);
  int n = atomic_fetch_add(&next_tree, 1);
  if (n >= MAX_XML) {
    exception(e, "java/io/IOException", "XML tree limit");
    return 0;
  }
  jbyte *data = (*e)->GetByteArrayElements(e, bytes, NULL);
  if (!data)
    return 0;
  ax_tree(trees + n);
  int err = ax_tree_set(trees + n, data, len, true);
  (*e)->ReleaseByteArrayElements(e, bytes, data, JNI_ABORT);
  if (err) {
    ax_tree_done(trees + n);
    exception(e, "java/io/IOException", "Invalid XML");
    return 0;
  }
  atomic_store(&tree_live[n], 1);
  return TREE_BASE + n;
}
static void xml_close(JNIEnv *e, jclass c, jlong id) {
  AxTree *tree = xml_tree(e, id);
  if (!tree)
    return;
  if (atomic_exchange(&tree_live[id - TREE_BASE], 0))
    ax_tree_done(tree);
}
static jlong xml_strings(JNIEnv *e, jclass c, jlong id) {
  return xml_pool(e, id) ? id : 0;
}
static jlong xml_start(JNIEnv *e, jclass c, jlong id, jint source) {
  AxTree *tree = xml_tree(e, id);
  if (!tree)
    return 0;
  int n = atomic_fetch_add(&next_parser, 1);
  if (n >= MAX_XML) {
    exception(e, "java/lang/IllegalStateException", "XML parser limit");
    return 0;
  }
  ax_parser(parsers + n, tree);
  ax_restart(parsers + n);
  ax_source(parsers + n, source);
  atomic_store(&parser_owner[n], id);
  return PARSER_BASE + n;
}
static void xml_stop(JNIEnv *e, jclass c, jlong id) {
  if (xml_parser(e, id))
    atomic_store(&parser_owner[id - PARSER_BASE], 0);
}
// XmlBlock primitive queries use ART's CriticalNative ABI without JNI
// arguments.
static AxParser *xml_critical(jlong id) {
  if (id < PARSER_BASE || id >= PARSER_BASE + MAX_XML)
    return NULL;
  int n = id - PARSER_BASE;
  int tree = atomic_load(&parser_owner[n]);
  if (tree < TREE_BASE || tree >= TREE_BASE + MAX_XML ||
      !atomic_load(&tree_live[tree - TREE_BASE]))
    return NULL;
  return parsers + n;
}
static jint xml_next(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  for (;;)
    switch (ax_next(p)) {
    case 0x100:
    case 0x101:
      continue;
    case 0x102:
      return 2;
    case 0x103:
      return 3;
    case 0x104:
      return 4;
    case 1:
      return 1;
    default:
      return -1;
    }
}
// XML query functions
extern int32_t ax_getElementNameID(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser16getElementNameIDEv");
static jint xml_getElementNameID(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  return ax_getElementNameID(p);
}
extern int32_t ax_getElementNamespaceID(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser21getElementNamespaceIDEv");
static jint xml_getElementNamespaceID(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  return ax_getElementNamespaceID(p);
}
extern int32_t ax_getTextID(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser9getTextIDEv");
static jint xml_getTextID(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  return ax_getTextID(p);
}
extern uint32_t ax_getLineNumber(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser13getLineNumberEv");
static jint xml_getLineNumber(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  return ax_getLineNumber(p);
}
extern uint32_t ax_getSourceResourceId(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser19getSourceResourceIdEv");
static jint xml_getSourceResourceId(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  return ax_getSourceResourceId(p);
}
extern size_t ax_getAttributeCount(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser17getAttributeCountEv");
static jint xml_getAttributeCount(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  return ax_getAttributeCount(p);
}
extern int32_t ax_getAttributeData(const AxParser *, size_t) __asm__(
    "_ZNK7android12ResXMLParser16getAttributeDataEm");
static jint xml_getAttributeData(jlong id, jint index) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  if ((size_t)index >= ax_getAttributeCount(p)) {
    return -1;
  }
  return ax_getAttributeData(p, index);
}
extern int32_t ax_getAttributeDataType(const AxParser *, size_t) __asm__(
    "_ZNK7android12ResXMLParser20getAttributeDataTypeEm");
static jint xml_getAttributeDataType(jlong id, jint index) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  if ((size_t)index >= ax_getAttributeCount(p)) {
    return -1;
  }
  return ax_getAttributeDataType(p, index);
}
extern int32_t ax_getAttributeNameID(const AxParser *, size_t) __asm__(
    "_ZNK7android12ResXMLParser18getAttributeNameIDEm");
static jint xml_getAttributeNameID(jlong id, jint index) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  if ((size_t)index >= ax_getAttributeCount(p)) {
    return -1;
  }
  return ax_getAttributeNameID(p, index);
}
extern int32_t ax_getAttributeNamespaceID(const AxParser *, size_t) __asm__(
    "_ZNK7android12ResXMLParser23getAttributeNamespaceIDEm");
static jint xml_getAttributeNamespaceID(jlong id, jint index) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  if ((size_t)index >= ax_getAttributeCount(p)) {
    return -1;
  }
  return ax_getAttributeNamespaceID(p, index);
}
extern uint32_t ax_getAttributeNameResID(const AxParser *, size_t) __asm__(
    "_ZNK7android12ResXMLParser21getAttributeNameResIDEm");
static jint xml_getAttributeNameResID(jlong id, jint index) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  if ((size_t)index >= ax_getAttributeCount(p)) {
    return -1;
  }
  return ax_getAttributeNameResID(p, index);
}
extern int32_t ax_getAttributeValueStringID(const AxParser *, size_t) __asm__(
    "_ZNK7android12ResXMLParser25getAttributeValueStringIDEm");
static jint xml_getAttributeValueStringID(jlong id, jint index) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  if ((size_t)index >= ax_getAttributeCount(p)) {
    return -1;
  }
  return ax_getAttributeValueStringID(p, index);
}
extern long ax_index(
    const AxParser *, const uint16_t *, size_t, const uint16_t *,
    size_t) __asm__("_ZNK7android12ResXMLParser16indexOfAttributeEPKDsmS2_m");
extern long
ax_id_index(const AxParser *) __asm__("_ZNK7android12ResXMLParser9indexOfIDEv");
extern long ax_class_index(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser12indexOfClassEv");
extern long ax_style_index(const AxParser *) __asm__(
    "_ZNK7android12ResXMLParser12indexOfStyleEv");
static jint xml_index(JNIEnv *e, jclass c, jlong parser, jstring ns,
                      jstring name) {
  AxParser *p = xml_parser(e, parser);
  if (!p || !name)
    return -1;
  jsize a = ns ? (*e)->GetStringLength(e, ns) : 0,
        b = (*e)->GetStringLength(e, name);
  const jchar *space = a ? (*e)->GetStringChars(e, ns, NULL) : NULL;
  if (a && !space)
    return -1;
  const jchar *attr = (*e)->GetStringChars(e, name, NULL);
  long n = attr ? ax_index(p, space, a, attr, b) : -1;
  if (attr)
    (*e)->ReleaseStringChars(e, name, attr);
  if (space)
    (*e)->ReleaseStringChars(e, ns, space);
  return n < 0 ? -1 : n;
}
static jint xml_id(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  long n = ax_id_index(p);
  return n < 0 ? -1 : ax_getAttributeValueStringID(p, n);
}
static jint xml_class(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return -1;
  long n = ax_class_index(p);
  return n < 0 ? -1 : ax_getAttributeValueStringID(p, n);
}
static jint xml_style(jlong id) {
  AxParser *p = xml_critical(id);
  if (!p)
    return 0;
  long n = ax_style_index(p);
  if (n < 0)
    return 0;
  int type = ax_getAttributeDataType(p, n);
  return type == 1 || type == 2 ? ax_getAttributeData(p, n) : 0;
}
static int register_xml(JNIEnv *e) {
  jclass klass = (*e)->FindClass(e, "android/content/res/XmlBlock");
  if (!klass)
    return 0;
  JNINativeMethod methods[] = {
      {"nativeGetAttributeIndex", "(JLjava/lang/String;Ljava/lang/String;)I",
       xml_index},
      {"nativeGetIdAttribute", "(J)I", xml_id},
      {"nativeGetClassAttribute", "(J)I", xml_class},
      {"nativeGetStyleAttribute", "(J)I", xml_style},
      {"nativeCreateParseState", "(JI)J", xml_start},
      {"nativeDestroy", "(J)V", xml_close},
      {"nativeDestroyParseState", "(J)V", xml_stop},
      {"nativeGetStringBlock", "(J)J", xml_strings},
      {"nativeNext", "(J)I", xml_next},
      {"nativeGetName", "(J)I", xml_getElementNameID},
      {"nativeGetNamespace", "(J)I", xml_getElementNamespaceID},
      {"nativeGetText", "(J)I", xml_getTextID},
      {"nativeGetLineNumber", "(J)I", xml_getLineNumber},
      {"nativeGetSourceResId", "(J)I", xml_getSourceResourceId},
      {"nativeGetAttributeCount", "(J)I", xml_getAttributeCount},
      {"nativeGetAttributeData", "(JI)I", xml_getAttributeData},
      {"nativeGetAttributeDataType", "(JI)I", xml_getAttributeDataType},
      {"nativeGetAttributeName", "(JI)I", xml_getAttributeNameID},
      {"nativeGetAttributeNamespace", "(JI)I", xml_getAttributeNamespaceID},
      {"nativeGetAttributeResource", "(JI)I", xml_getAttributeNameResID},
      {"nativeGetAttributeStringValue", "(JI)I", xml_getAttributeValueStringID},
  };
  return (*e)->RegisterNatives(e, klass, methods,
                               sizeof methods / sizeof methods[0]) == JNI_OK;
}

extern long ax_xml_value(const AxParser *, size_t, AxValue *) __asm__(
    "_ZNK7android12ResXMLParser17getAttributeValueEmPNS_9Res_valueE");
static jboolean xml_retrieve(JNIEnv *e, jclass c, jlong id, jlong parser,
                             jintArray attrs, jintArray data,
                             jintArray indices) {
  if (!valid_manager(id, 2) || !attrs || !data || !indices)
    return JNI_FALSE;
  AxParser *p = xml_parser(e, parser);
  if (!p)
    return JNI_FALSE;
  jsize n = (*e)->GetArrayLength(e, attrs);
  if (n > 4096 || (*e)->GetArrayLength(e, data) < 7 * n ||
      (*e)->GetArrayLength(e, indices) < 1 + n)
    return JNI_FALSE;
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!table)
    return JNI_FALSE;
  size_t count = ax_getAttributeCount(p);
  if (count > 4096)
    return JNI_FALSE;
  jint used = 0;
  for (jint i = 0; i < n; i++) {
    jint key;
    (*e)->GetIntArrayRegion(e, attrs, i, 1, &key);
    if ((*e)->ExceptionCheck(e))
      return JNI_FALSE;
    AxConfig config = {0};
    AxValue value = {0};
    uint32_t flags = 0, final = 0;
    long block = -1;
    for (size_t j = 0; j < count; j++) {
      if (!key || ax_getAttributeNameResID(p, j) != (uint32_t)key)
        continue;
      if (ax_xml_value(p, j, &value) < 0)
        return JNI_FALSE;
      if (value.type == 1 && value.data) {
        block = ax_resolve(table, &value, 0, &final, &flags, &config);
        if (block < 0 && value.type != 1)
          return JNI_FALSE;
      } else if (value.type == 1)
        value = (AxValue){0};
      break;
    }
    jint out[] = {value.type,
                  value.data,
                  block < 0 ? -1 : ax_cookie(table, block),
                  final,
                  flags,
                  config.density,
                  ax_getSourceResourceId(p)};
    (*e)->SetIntArrayRegion(e, data, i * 7, 7, out);
    if ((*e)->ExceptionCheck(e))
      return JNI_FALSE;
    if (value.type || value.data == 1) {
      (*e)->SetIntArrayRegion(e, indices, ++used, 1, &i);
      if ((*e)->ExceptionCheck(e))
        return JNI_FALSE;
    }
  }
  (*e)->SetIntArrayRegion(e, indices, 0, 1, &used);
  return !(*e)->ExceptionCheck(e);
}
typedef struct {
  long block;
  uint32_t key;
  AxValue value;
} AxBagEntry;
_Static_assert(sizeof(AxBagEntry) == 24, "Android 14 x86_64 bag layout");
extern long
ax_bag(const void *, uint32_t, const AxBagEntry **, uint32_t *) __asm__(
    "_ZNK7android8ResTable12getBagLockedEjPPKNS0_9bag_entryEPj");
extern void ax_table_lock(const void *) __asm__("_ZNK7android8ResTable4lockEv");
extern void
ax_table_unlock(const void *) __asm__("_ZNK7android8ResTable6unlockEv");
// Resource bag memory is owned by ResTable. Copy a single selected value
// while locked and release the lock before resolving further references.
static long bag_attr(const void *table, uint32_t style, uint32_t key,
                     AxValue *out, uint32_t *flags) {
  const AxBagEntry *entries = NULL;
  uint32_t mask = 0;
  long block = -1;
  ax_table_lock(table);
  long count = ax_bag(table, style, &entries, &mask);
  for (long i = 0; i < count; i++) {
    if (entries[i].key == key) {
      *out = entries[i].value;
      block = entries[i].block;
      *flags |= mask;
      break;
    }
  }
  ax_table_unlock(table);
  return block;
}
// ToastPresenter requests Android's cross-user package list. Copy the
// bag before any JNI work, then resolve each reference against its pool.
static jobjectArray string_array(JNIEnv *e, jclass c, jlong id, jint resid) {
  if (!valid_manager(id, 2))
    return NULL;
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!table)
    return NULL;
  AxBagEntry items[256];
  const AxBagEntry *source = NULL;
  uint32_t mask = 0;
  ax_table_lock(table);
  long count = ax_bag(table, resid, &source, &mask);
  if (count > 0 && count <= 256)
    __builtin_memcpy(items, source, count * sizeof(*source));
  ax_table_unlock(table);
  if (count < 0 || count > 256)
    return NULL;
  jclass string = (*e)->FindClass(e, "java/lang/String");
  if (!string)
    return NULL;
  jobjectArray output = (*e)->NewObjectArray(e, count, string, NULL);
  if (!output)
    return NULL;
  for (long i = 0; i < count; i++) {
    AxConfig config = {0};
    uint32_t flags = mask, final = resid;
    AxValue value = items[i].value;
    long block =
        ax_resolve(table, &value, items[i].block, &final, &flags, &config);
    if (block < 0 || value.type != 3)
      continue;
    const void *pool = ax_block(table, block);
    if (!pool || value.data >= ax_size(pool))
      return NULL;
    AxText text = ax_text(pool, value.data);
    if (text.error || !text.text || text.len > 0x7fffffff)
      return NULL;
    jstring item = (*e)->NewString(e, text.text, text.len);
    if (!item)
      return NULL;
    (*e)->SetObjectArrayElement(e, output, i, item);
    (*e)->DeleteLocalRef(e, item);
    if ((*e)->ExceptionCheck(e))
      return NULL;
  }
  return output;
}
static jint get_bag_value(JNIEnv *e, jclass c, jlong id, jint resid, jint key,
                          jobject output) {
  if (!valid_manager(id, 2) || !output)
    return -1;
  const void *t = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!t)
    return -1;
  AxConfig config = {0};
  AxValue value = {0};
  uint32_t flags = 0, final = resid;
  long block = bag_attr(t, resid, key, &value, &flags);
  if (block < 0)
    return -1;
  block = ax_resolve(t, &value, block, &final, &flags, &config);
  if (block < 0)
    return -1;
  int32_t cookie = ax_cookie(t, block);
  jclass type = (*e)->GetObjectClass(e, output);
  if (!type)
    return -1;
  if (!set_int_field(e, type, output, "type", value.type) ||
      !set_int_field(e, type, output, "data", value.data) ||
      !set_int_field(e, type, output, "assetCookie", cookie) ||
      !set_int_field(e, type, output, "resourceId", final) ||
      !set_int_field(e, type, output, "changingConfigurations", flags) ||
      !set_int_field(e, type, output, "density", config.density))
    return -1;
  return cookie;
}
static uint32_t style_from_theme(AxTheme *t, uint32_t attr, uint32_t fallback,
                                 uint32_t *flags) {
  AxValue value = {0};
  if (attr && ax_attr(t, attr, &value, flags) >= 0 && value.type == 1)
    return value.data;
  return fallback;
}
static uint32_t style_from_xml(AxTheme *t, AxParser *p, uint32_t *flags) {
  if (!p)
    return 0;
  long idx = ax_style_index(p);
  AxValue v = {0};
  if (idx < 0 || ax_xml_value(p, idx, &v) < 0)
    return 0;
  if (v.type == 2)
    return style_from_theme(t, v.data, 0, flags);
  return v.type == 1 ? v.data : 0;
}
static int styled_value(const void *table, AxTheme *t, AxParser *p,
                        uint32_t requested, uint32_t key, uint32_t style,
                        uint32_t style_flags, uint32_t defaults,
                        uint32_t default_flags, jint *out) {
  AxValue value = {0};
  AxConfig config = {0};
  uint32_t flags = 0, final = 0, source = 0;
  long block = -1;
  bool raw = false;
  if (requested) {
    value.type = 2;
    value.data = requested;
    block = 0;
  }
  if (p && key && !requested) {
    size_t count = ax_getAttributeCount(p);
    if (count > 4096)
      return 0;
    for (size_t j = 0; j < count; j++) {
      if (ax_getAttributeNameResID(p, j) != key)
        continue;
      if (ax_xml_value(p, j, &value) < 0)
        return 0;
      raw = value.type != 1 && value.type != 2;
      block = 0;
      source = ax_getSourceResourceId(p);
      break;
    }
  }
  if (block < 0 && style) {
    block = bag_attr(table, style, key, &value, &flags);
    if (block >= 0) {
      flags |= style_flags;
      source = style;
    }
  }
  if (block < 0 && defaults) {
    block = bag_attr(table, defaults, key, &value, &flags);
    if (block >= 0) {
      flags |= default_flags;
      source = defaults;
    }
  }
  if (block < 0 && key)
    block = ax_attr(t, key, &value, &flags);
  if (block >= 0 && !raw)
    block = ax_attr_resolve(t, &value, block, &final, &flags, &config);
  if (block < 0 || (value.type == 1 && !value.data))
    value = (AxValue){0};
  out[0] = value.type;
  out[1] = value.data;
  out[2] = (raw || block < 0) ? -1 : ax_cookie(table, block);
  out[3] = final;
  out[4] = flags;
  out[5] = config.density;
  out[6] = source;
  return 1;
}
static jint changing(JNIEnv *e, jclass c, jlong token) {
  if (token < 1 || token > 128 || !atomic_load(&owner[token - 1])) {
    exception(e, "java/lang/IllegalStateException", "Unknown theme");
    return 0;
  }
  return ax_changes(&themes[token - 1]);
}
// Android 14 TypedArray stores seven words per requested attribute. Its
// framework caller supplies addresses of non-movable arrays on the ART heap.
static void typed_array(JNIEnv *e, jclass c, jlong id, jlong token,
                        jint defattr, jint defres, jlong parser,
                        jintArray attrs, jlong values, jlong indices) {
  AxTheme *t = lookup_theme(e, id, token);
  if (!t)
    return;
  AxParser *p = parser ? xml_parser(e, parser) : NULL;
  if (parser && !p)
    return;
  uint32_t style_flags = 0, default_flags = 0;
  uint32_t style = style_from_xml(t, p, &style_flags);
  uint32_t defaults = style_from_theme(t, defattr, defres, &default_flags);
  if (!attrs || values <= 0 || indices <= 0 || ((values | indices) & 3)) {
    exception(e, "java/lang/IllegalArgumentException", "Invalid typed array");
    return;
  }
  jsize n = (*e)->GetArrayLength(e, attrs);
  if (n > 4096 || values > 0x80000000LL - n * 28 ||
      indices > 0x80000000LL - (n + 1) * 4) {
    exception(e, "java/lang/IllegalArgumentException", "Oversized typed array");
    return;
  }
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!table) {
    exception(e, "java/lang/IllegalStateException", "Missing resource table");
    return;
  }
  jint *out = (jint *)(intptr_t)values, *list = (jint *)(intptr_t)indices;
  int used = 0;
  for (int i = 0; i < n; i++, out += 7) {
    jint key;
    (*e)->GetIntArrayRegion(e, attrs, i, 1, &key);
    if ((*e)->ExceptionCheck(e))
      return;
    if (!styled_value(table, t, p, 0, key, style, style_flags, defaults,
                      default_flags, out)) {
      exception(e, "java/lang/IllegalArgumentException",
                "Invalid XML attribute");
      return;
    }
    if (out[0] || out[1] == 1)
      list[++used] = i;
  }
  list[0] = used;
}
static jboolean resolve_attrs(JNIEnv *e, jclass c, jlong id, jlong token,
                              jint defattr, jint defres, jintArray in,
                              jintArray attrs, jintArray data,
                              jintArray indices) {
  AxTheme *t = lookup_theme(e, id, token);
  if (!t || !attrs || !data || !indices)
    return JNI_FALSE;
  jsize count = (*e)->GetArrayLength(e, attrs);
  if (count > 4096 || (*e)->GetArrayLength(e, data) < count * 7 ||
      (*e)->GetArrayLength(e, indices) < 1 + count ||
      (in && (*e)->GetArrayLength(e, in) < count))
    return JNI_FALSE;
  const void *table = ax_resources(&managers[id - SYSTEM_MANAGER], false);
  if (!table)
    return JNI_FALSE;
  uint32_t flags = 0, defaults = style_from_theme(t, defattr, defres, &flags);
  jint used = 0;
  for (jint i = 0; i < count; i++) {
    jint key, requested = 0, out[7];
    (*e)->GetIntArrayRegion(e, attrs, i, 1, &key);
    if ((*e)->ExceptionCheck(e))
      return JNI_FALSE;
    if (in) {
      (*e)->GetIntArrayRegion(e, in, i, 1, &requested);
      if ((*e)->ExceptionCheck(e))
        return JNI_FALSE;
    }
    if (!styled_value(table, t, NULL, requested, key, 0, 0, defaults, flags,
                      out))
      return JNI_FALSE;
    (*e)->SetIntArrayRegion(e, data, i * 7, 7, out);
    if ((*e)->ExceptionCheck(e))
      return JNI_FALSE;
    if (out[0] || out[1] == 1) {
      (*e)->SetIntArrayRegion(e, indices, ++used, 1, &i);
      if ((*e)->ExceptionCheck(e))
        return JNI_FALSE;
    }
  }
  (*e)->SetIntArrayRegion(e, indices, 0, 1, &used);
  return !(*e)->ExceptionCheck(e);
}
static jlong theme_finalizer(JNIEnv *e, jclass c) {
  return (jlong)(intptr_t)drop_theme;
}
static jlong theme_create(JNIEnv *e, jclass c, jlong ptr) {
  if (!((ptr == 1 && atomic_load(&apks[0].state) == 2) ||
        valid_manager(ptr, 2))) {
    exception(e, "java/lang/IllegalStateException", "No asset manager");
    return 0;
  }
  const void *t = ptr == 1
                      ? apks[0].table
                      : ax_resources(&managers[ptr - SYSTEM_MANAGER], false);
  if (!t) {
    exception(e, "java/lang/IllegalStateException", "Missing resource table");
    return 0;
  }
  int slot = atomic_fetch_add(&next_theme, 1);
  if (slot >= 128) {
    exception(e, "java/lang/OutOfMemoryError", "Unable to allocate theme");
    return 0;
  }
  ax_theme_init(&themes[slot], t);
  atomic_store(&owner[slot], ptr);
  atomic_fetch_add(&theme_count, 1);
  return slot + 1;
}
static int check_theme(JNIEnv *e) {
  if (!register_xml(e))
    return 0;
  jclass c = (*e)->FindClass(e, "android/content/res/AssetManager");
  if (!c)
    return 0;
  JNINativeMethod methods[] = {
      {"nativeResolveAttrs", "(JJII[I[I[I[I)Z", resolve_attrs},
      {"nativeRetrieveAttributes", "(JJ[I[I[I)Z", xml_retrieve},
      {"nativeGetResourcePackageName", "(JI)Ljava/lang/String;", resource_package},
      {"nativeGetResourceIdentifier", "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;)I", resource_identifier},
      {"nativeGetResourceName", "(JI)Ljava/lang/String;", resource_name},
      {"nativeList", "(JLjava/lang/String;)[Ljava/lang/String;", asset_list},
      {"nativeOpenAssetFd", "(JLjava/lang/String;[J)Landroid/os/ParcelFileDescriptor;", asset_fd},
      {"nativeOpenNonAsset", "(JILjava/lang/String;I)J", stream_nonasset},
      {"nativeOpenAsset", "(JLjava/lang/String;I)J", stream_open},
      {"nativeAssetDestroy", "(J)V", stream_close},
      {"nativeAssetGetLength", "(J)J", stream_length},
      {"nativeAssetGetRemainingLength", "(J)J", stream_remaining},
      {"nativeAssetSeek", "(JJI)J", stream_seek},
      {"nativeAssetReadChar", "(J)I", stream_byte},
      {"nativeAssetRead", "(J[BII)I", stream_read},
      {"nativeOpenXmlAsset", "(JILjava/lang/String;)J", xml_open},
      {"nativeGetResourceTypeName", "(JI)Ljava/lang/String;", resource_type},
      {"nativeApplyStyle", "(JJIIJ[IJJ)V", typed_array},
      {"nativeThemeGetChangingConfigurations", "(J)I", changing},
      {"nativeThemeApplyStyle", "(JJIZ)V", apply_style},
      {"nativeThemeCopy", "(JJJJ)V", copy_theme},
      {"nativeThemeRebase", "(JJ[I[ZI)V", rebase},
      {"nativeThemeGetAttributeValue", "(JJILandroid/util/TypedValue;Z)I",
       attr},
      {"nativeGetResourceStringArray", "(JI)[Ljava/lang/String;", string_array},
      {"nativeGetResourceBagValue", "(JIILandroid/util/TypedValue;)I",
       get_bag_value},
      {"nativeGetResourceValue", "(JISLandroid/util/TypedValue;Z)I", get_value},
      {"nativeSetConfiguration", "(JIILjava/lang/String;IIIIIIIIIIIIIIII)V",
       configure},
      {"nativeCreate", "()J", new_manager},
      {"nativeDestroy", "(J)V", destroy_manager},
      {"nativeSetApkAssets", "(J[Landroid/content/res/ApkAssets;Z)V",
       set_assets},
      {"nativeThemeCreate", "(J)J", (void *)theme_create},
      {"nativeGetThemeFreeFunction", "()J", (void *)theme_finalizer}};
  if ((*e)->RegisterNatives(e, c, methods,
                            sizeof methods / sizeof methods[0]) != JNI_OK)
    return 0;
  jmethodID ctor = (*e)->GetStaticMethodID(e, c, "nativeThemeCreate", "(J)J");
  if (!ctor)
    return 0;
  jmethodID fin = (*e)->GetStaticMethodID(e, c, "getThemeFreeFunction", "()J");
  if (!fin)
    return 0;
  jlong release = (*e)->CallStaticLongMethod(e, c, fin);
  if (!release || (*e)->ExceptionCheck(e))
    return 0;
  jclass n = (*e)->FindClass(e, "libcore/util/NativeAllocationRegistry");
  if (!n)
    return 0;
  jmethodID apply = (*e)->GetStaticMethodID(e, n, "applyFreeFunction", "(JJ)V");
  if (!apply)
    return 0;
  jlong theme = (*e)->CallStaticLongMethod(e, c, ctor, (jlong)1);
  if (!theme || (*e)->ExceptionCheck(e) || atomic_load(&theme_count) != 1)
    return 0;
  (*e)->CallStaticVoidMethod(e, n, apply, release, theme);
  return !(*e)->ExceptionCheck(e) && !atomic_load(&theme_count);
}

static int check_assets(JNIEnv *e) {
  if (!register_trace(e) || !register_assets(e))
    return 0;
  jclass c = (*e)->FindClass(e, "android/content/res/ApkAssets");
  if (!c)
    return 0;
  jmethodID ctor = (*e)->GetStaticMethodID(
      e, c, "loadFromPath",
      "(Ljava/lang/String;I)Landroid/content/res/ApkAssets;");
  if (!ctor)
    return 0;
  jmethodID fetch = (*e)->GetMethodID(e, c, "getStringFromPool",
                                      "(I)Ljava/lang/CharSequence;");
  if (!fetch)
    return 0;
  jmethodID close = (*e)->GetMethodID(e, c, "close", "()V");
  if (!close)
    return 0;
  jstring path = (*e)->NewStringUTF(e, paths[0]);
  if (!path)
    return 0;
  jobject apk = (*e)->CallStaticObjectMethod(e, c, ctor, path, (jint)0);
  if (!apk || (*e)->ExceptionCheck(e))
    return 0;
  const void *t = apks[0].table;
  static const uint16_t label[] = u"com.beemdevelopment.aegis:string/app_name";
  static const uint16_t layout[] =
      u"com.beemdevelopment.aegis:layout/activity_main";
  static const uint16_t twofas_label[] = u"com.twofasapp:string/android__app_name";
  if (game) {
    // Some releases specify a literal application title in AndroidManifest.
    if (!t || !check_theme(e)) return 0;
    if (game->label && !lookup_id(t, game->resource, game->resource_size,
                                 game->label, e, apk, fetch, game->title))
      return 0;
  } else if (twofas) {
    if (!t || !lookup_id(t, twofas_label, sizeof twofas_label / 2 - 1,
                         0x7f120023, e, apk, fetch, "2FAS Auth") || !check_theme(e))
      return 0;
  } else if (!t ||
      !lookup_id(t, label, sizeof label / 2 - 1, 0x7f130030, e, apk, fetch,
                 "Aegis") ||
      !lookup_id(t, layout, sizeof layout / 2 - 1, 0x7f0c0023, e, apk, fetch,
                 "res/v9.xml") ||
      !check_theme(e))
    return 0;
  (*e)->CallVoidMethod(e, apk, close);
  if ((*e)->ExceptionCheck(e) || atomic_load(&apks[0].state) != 3)
    return 0;
  const char done[] = "AXE_RESOURCES_OK app_name activity_main theme\n";
  if (!twofas && !game) write(1, done, sizeof done - 1);
  return 1;
}
// Exercise Android's system resource bootstrap, including the framework
// package and the configuration supplied by ResourcesImpl.
static int check_system_resources(JNIEnv *e) {
  jclass c = (*e)->FindClass(e, "android/content/res/Resources");
  if (!c)
    return 0;
  jmethodID get = (*e)->GetStaticMethodID(e, c, "getSystem",
                                          "()Landroid/content/res/Resources;");
  if (!get)
    return 0;
  jobject resources = (*e)->CallStaticObjectMethod(e, c, get);
  if (!resources || (*e)->ExceptionCheck(e) ||
      !valid_manager(SYSTEM_MANAGER, 2))
    return 0;
  jmethodID assets = (*e)->GetMethodID(e, c, "getAssets",
                                       "()Landroid/content/res/AssetManager;");
  if (!assets)
    return 0;
  jobject manager = (*e)->CallObjectMethod(e, resources, assets);
  if (!manager || (*e)->ExceptionCheck(e))
    return 0;
  jclass type = (*e)->GetObjectClass(e, manager);
  if (!type)
    return 0;
  jmethodID list = (*e)->GetMethodID(e, type, "getApkAssets",
                                     "()[Landroid/content/res/ApkAssets;");
  if (!list)
    return 0;
  jobjectArray array = (*e)->CallObjectMethod(e, manager, list);
  if (!array || (*e)->ExceptionCheck(e) || (*e)->GetArrayLength(e, array) != 1)
    return 0;
  const char done[] = "AXE_SYSTEM_RESOURCES_OK framework-res.apk\n";
  write(1, done, sizeof done - 1);
  return 1;
}
