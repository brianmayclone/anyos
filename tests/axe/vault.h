// Create an empty, process-local encrypted vault. Only the explicit
// diagnostic mode supplies an account and checks a synthetic entry.
static int check_vault(JNIEnv *env, jobject loader, jmethodID load,
                       jobject account, jobject *file, jobject *key) {
// Never write the serialized record or its plaintext to disk or stdout.
#define REQUIRE_REF(var, expr)                                                 \
  do {                                                                         \
    (var) = (expr);                                                            \
    if (!(var) || (*env)->ExceptionCheck(env))                                 \
      goto failure;                                                            \
  } while (0)
#define LOAD_APP(var, klass)                                                   \
  do {                                                                         \
    jstring cn;                                                                \
    REQUIRE_REF(                                                               \
        cn, (*env)->NewStringUTF(env, "com.beemdevelopment.aegis." klass));    \
    REQUIRE_REF(var, (*env)->CallObjectMethod(env, loader, load, cn));         \
  } while (0)
  jclass entry_class, credentials_class, file_class;
  LOAD_APP(entry_class, "vault.VaultEntry");
  LOAD_APP(credentials_class, "vault.VaultFileCredentials");
  LOAD_APP(file_class, "vault.VaultFile");
  jmethodID init_entry, init_credentials, serialize_entry, read_entry, equal,
      from_bytes, to_bytes, encrypt, decrypt;
  REQUIRE_REF(init_entry, (*env)->GetMethodID(
                              env, entry_class, "<init>",
                              "(Lcom/beemdevelopment/aegis/otp/OtpInfo;Ljava/"
                              "lang/String;Ljava/lang/String;)V"));
  REQUIRE_REF(init_credentials,
              (*env)->GetMethodID(env, credentials_class, "<init>", "()V"));
  REQUIRE_REF(serialize_entry, (*env)->GetMethodID(env, entry_class, "toJson",
                                                   "()Lorg/json/JSONObject;"));
  REQUIRE_REF(read_entry, (*env)->GetStaticMethodID(
                              env, entry_class, "fromJson",
                              "(Lorg/json/JSONObject;)Lcom/beemdevelopment/"
                              "aegis/vault/VaultEntry;"));
  REQUIRE_REF(equal, (*env)->GetMethodID(env, entry_class, "equals",
                                         "(Ljava/lang/Object;)Z"));
  REQUIRE_REF(from_bytes,
              (*env)->GetStaticMethodID(
                  env, file_class, "fromBytes",
                  "([B)Lcom/beemdevelopment/aegis/vault/VaultFile;"));
  REQUIRE_REF(to_bytes,
              (*env)->GetMethodID(env, file_class, "toBytes", "()[B"));
  REQUIRE_REF(encrypt,
              (*env)->GetMethodID(env, file_class, "setContent",
                                  "(Lorg/json/JSONObject;Lcom/beemdevelopment/"
                                  "aegis/vault/VaultFileCredentials;)V"));
  REQUIRE_REF(decrypt, (*env)->GetMethodID(
                           env, file_class, "getContent",
                           "(Lcom/beemdevelopment/aegis/vault/"
                           "VaultFileCredentials;)Lorg/json/JSONObject;"));
  jobject entry_obj = NULL, credentials, json_entry = NULL, vault_file;
  REQUIRE_REF(credentials,
              (*env)->NewObject(env, credentials_class, init_credentials));
  if (account) {
    jstring title, issuer;
    REQUIRE_REF(title, (*env)->NewStringUTF(env, "AXE private synthetic entry"));
    REQUIRE_REF(issuer, (*env)->NewStringUTF(env, "RFC 6238"));
    REQUIRE_REF(entry_obj, (*env)->NewObject(env, entry_class, init_entry,
                                             account, title, issuer));
    REQUIRE_REF(json_entry,
                (*env)->CallObjectMethod(env, entry_obj, serialize_entry));
  }
  const char initial[] = "{\"version\":1,\"header\":{},\"db\":{}}";
  jbyteArray empty;
  REQUIRE_REF(empty, (*env)->NewByteArray(env, sizeof initial - 1));
  (*env)->SetByteArrayRegion(env, empty, 0, sizeof initial - 1,
                             (const jbyte *)initial);
  if ((*env)->ExceptionCheck(env))
    goto failure;
  REQUIRE_REF(vault_file, (*env)->CallStaticObjectMethod(env, file_class,
                                                         from_bytes, empty));
  jmethodID database_ctor, array_get, put, get;
  jobject db_json, entries, appended;
  jclass dbtype, arraytype;
  REQUIRE_REF(dbtype, (*env)->FindClass(env, "org/json/JSONObject"));
  REQUIRE_REF(database_ctor, (*env)->GetMethodID(env, dbtype, "<init>",
                                                 "(Ljava/lang/String;)V"));
  jstring schema;
  REQUIRE_REF(schema, (*env)->NewStringUTF(
                          env, "{\"version\":3,\"entries\":[],\"groups\":[],"
                               "\"icons_optimized\":true}"));
  REQUIRE_REF(db_json, (*env)->NewObject(env, dbtype, database_ctor, schema));
  REQUIRE_REF(array_get,
              (*env)->GetMethodID(env, dbtype, "getJSONArray",
                                  "(Ljava/lang/String;)Lorg/json/JSONArray;"));
  jstring field;
  REQUIRE_REF(field, (*env)->NewStringUTF(env, "entries"));
  REQUIRE_REF(entries,
              (*env)->CallObjectMethod(env, db_json, array_get, field));
  REQUIRE_REF(arraytype, (*env)->GetObjectClass(env, entries));
  if (account) {
    REQUIRE_REF(put,
                (*env)->GetMethodID(env, arraytype, "put",
                                    "(Ljava/lang/Object;)Lorg/json/JSONArray;"));
    REQUIRE_REF(appended,
                (*env)->CallObjectMethod(env, entries, put, json_entry));
  }
  (*env)->CallVoidMethod(env, vault_file, encrypt, db_json, credentials);
  if ((*env)->ExceptionCheck(env))
    goto failure;
  jbyteArray bytes;
  REQUIRE_REF(bytes, (*env)->CallObjectMethod(env, vault_file, to_bytes));
  REQUIRE_REF(bytes, store_encrypted(env, bytes));
  jobject reopened, recovered, restored;
  REQUIRE_REF(reopened, (*env)->CallStaticObjectMethod(env, file_class,
                                                       from_bytes, bytes));
  REQUIRE_REF(recovered,
              (*env)->CallObjectMethod(env, reopened, decrypt, credentials));
  REQUIRE_REF(entries,
              (*env)->CallObjectMethod(env, recovered, array_get, field));
  if (account) {
    REQUIRE_REF(get, (*env)->GetMethodID(env, arraytype, "getJSONObject",
                                         "(I)Lorg/json/JSONObject;"));
    REQUIRE_REF(recovered, (*env)->CallObjectMethod(env, entries, get, 0));
    REQUIRE_REF(restored, (*env)->CallStaticObjectMethod(env, entry_class,
                                                         read_entry, recovered));
    if (!(*env)->CallBooleanMethod(env, entry_obj, equal, restored) ||
        (*env)->ExceptionCheck(env))
      goto failure;
  } else {
    jmethodID length;
    REQUIRE_REF(length, (*env)->GetMethodID(env, arraytype, "length", "()I"));
    if ((*env)->CallIntMethod(env, entries, length) || (*env)->ExceptionCheck(env))
      goto failure;
    const char empty_ok[] = "AXE_EMPTY_VAULT_OK\n";
    write(1, empty_ok, sizeof empty_ok - 1);
  }
  const char vault_ok[] = "AXE_AEGIS_VAULT_OK encrypted roundtrip\n";
  write(1, vault_ok, sizeof vault_ok - 1);
#undef REQUIRE_REF
#undef LOAD_APP
  *file = reopened;
  *key = credentials;
  return 1;
failure:
  return 0;
}
