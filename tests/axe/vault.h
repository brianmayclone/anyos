// Volatile exercise of the upstream Aegis vault classes, with a synthetic
// account only. The caller has already checked the APK and its TOTP result.
static int check_vault(JNIEnv *env, jobject loader, jmethodID load,
                       jobject account) {
// Serialize one synthetic Aegis entry with a fresh in-memory vault key.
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
  jstring title, issuer;
  REQUIRE_REF(title, (*env)->NewStringUTF(env, "AXE private synthetic entry"));
  REQUIRE_REF(issuer, (*env)->NewStringUTF(env, "RFC 6238"));
  jobject entry_obj, credentials, json_entry, vault_file;
  REQUIRE_REF(entry_obj, (*env)->NewObject(env, entry_class, init_entry,
                                           account, title, issuer));
  REQUIRE_REF(credentials,
              (*env)->NewObject(env, credentials_class, init_credentials));
  REQUIRE_REF(json_entry,
              (*env)->CallObjectMethod(env, entry_obj, serialize_entry));
  const char initial[] = "{\"version\":1,\"header\":{},\"db\":{}}";
  jbyteArray empty;
  REQUIRE_REF(empty, (*env)->NewByteArray(env, sizeof initial - 1));
  (*env)->SetByteArrayRegion(env, empty, 0, sizeof initial - 1,
                             (const jbyte *)initial);
  if ((*env)->ExceptionCheck(env))
    goto failure;
  REQUIRE_REF(vault_file, (*env)->CallStaticObjectMethod(env, file_class,
                                                         from_bytes, empty));
  (*env)->CallVoidMethod(env, vault_file, encrypt, json_entry, credentials);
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
  REQUIRE_REF(restored, (*env)->CallStaticObjectMethod(env, entry_class,
                                                       read_entry, recovered));
  if (!(*env)->CallBooleanMethod(env, entry_obj, equal, restored) ||
      (*env)->ExceptionCheck(env))
    goto failure;
  const char vault_ok[] = "AXE_AEGIS_VAULT_OK encrypted roundtrip\n";
  write(1, vault_ok, sizeof vault_ok - 1);
#undef REQUIRE_REF
#undef LOAD_APP

  return 1;
failure:
  return 0;
}
