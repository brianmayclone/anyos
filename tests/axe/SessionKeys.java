package org.anyos.axe;

import java.io.InputStream;
import java.io.OutputStream;
import java.security.*;
import java.security.cert.Certificate;
import java.security.spec.AlgorithmParameterSpec;
import java.util.*;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;

/** Software handles. Only the authenticated host profile survives a session. */
@SuppressWarnings("deprecation")
public final class SessionKeys extends Provider {
    private static final Map<String, Handle> keys = new HashMap<>();
    private static final Map<Handle, SecretKey> material = new IdentityHashMap<>();
    private SessionKeys(boolean cipher) {
        super(cipher ? "AXESessionGCM" : "AndroidKeyStore", 1.0, "AXE ephemeral software keys");
        if (cipher) {
            put("Cipher.AES/GCM/NoPadding", Gcm.class.getName());
            put("Cipher.AES/GCM/NoPadding SupportedKeyClasses", Handle.class.getName());
        } else {
            put("KeyStore.AndroidKeyStore", Store.class.getName());
            put("KeyGenerator.AES", Generate.class.getName());
        }
    }
    static void install() {
        if (Security.getProvider("AndroidKeyStore") != null ||
            Security.addProvider(new SessionKeys(false)) < 0 ||
            Security.insertProviderAt(new SessionKeys(true), 1) != 1)
            throw new ProviderException("Cannot register session keystore");
    }
    static void verify() throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        String name = "org.anyos.axe.synthetic";
        Class<?> builder = Class.forName("android.security.keystore.KeyGenParameterSpec$Builder");
        Object b = builder.getConstructor(String.class, int.class).newInstance(name, 3);
        builder.getMethod("setKeySize", int.class).invoke(b, 256);
        builder.getMethod("setBlockModes", String[].class).invoke(b, (Object)new String[]{"GCM"});
        builder.getMethod("setEncryptionPaddings", String[].class).invoke(b, (Object)new String[]{"NoPadding"});
        KeyGenerator g = KeyGenerator.getInstance("AES", "AndroidKeyStore");
        g.init((AlgorithmParameterSpec)builder.getMethod("build").invoke(b));
        SecretKey key = g.generateKey();
        try {
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, key);
            byte[] data = {7,42,10};
            byte[] encrypted = c.doFinal(data);
            Cipher d = Cipher.getInstance("AES/GCM/NoPadding");
            d.init(Cipher.DECRYPT_MODE, store.getKey(name, null), new GCMParameterSpec(128, c.getIV()));
            if (!Arrays.equals(d.doFinal(encrypted), data) || key.getEncoded() != null)
                throw new ProviderException("Session key self-test failed");
        } finally { store.deleteEntry(name); }
        if (store.containsAlias(name)) throw new ProviderException("Session key deletion failed");
    }
    // The launcher authenticates the complete archive before the private
    // restore pipe is opened. Key aliases are scoped to this process.
    static void exportProfile(java.io.DataOutputStream out) throws Exception {
        synchronized (keys) {
            out.writeInt(keys.size());
            for (Map.Entry<String,Handle> entry : keys.entrySet()) {
                byte[] key = material.get(entry.getValue()).getEncoded();
                try {
                    if (key.length != 32) throw new InvalidKeyException();
                    out.writeUTF(entry.getKey());
                    out.writeLong(entry.getValue().created);
                    out.write(key);
                } finally { Arrays.fill(key,(byte)0); }
            }
        }
    }
    static void importProfile(java.io.DataInputStream in) throws Exception {
        synchronized (keys) {
            int n = in.readInt();
            if (!keys.isEmpty() || n < 0 || n > 16) throw new InvalidKeyException();
            for (int i=0; i<n; ++i) {
                String alias = in.readUTF();
                if (alias.isEmpty() || alias.length()>128 || keys.containsKey(alias))
                    throw new InvalidKeyException();
                Handle h = new Handle();
                h.created = in.readLong();
                byte[] key = new byte[32];
                try {
                    in.readFully(key);
                    keys.put(alias,h);
                    material.put(h,new javax.crypto.spec.SecretKeySpec(key,"AES"));
                } finally { Arrays.fill(key,(byte)0); }
            }
        }
    }
    private static final class Handle implements SecretKey {
        private long created = System.currentTimeMillis();
        public String getAlgorithm() { return "AES"; }
        public String getFormat() { return null; }
        public byte[] getEncoded() { return null; }
        private void writeObject(java.io.ObjectOutputStream stream) throws java.io.IOException {
            throw new java.io.NotSerializableException();
        }
    }
    public static final class Store extends KeyStoreSpi {
        public void engineLoad(InputStream in, char[] pass) throws java.io.IOException {
            if (in != null || pass != null) throw new java.io.IOException("No import");
        }
        public void engineStore(OutputStream out, char[] pass) throws java.io.IOException {
            throw new java.io.IOException("No export");
        }
        public Key engineGetKey(String name, char[] pass) throws UnrecoverableKeyException {
            if (pass != null) throw new UnrecoverableKeyException();
            synchronized (keys) { return keys.get(name); }
        }
        public void engineDeleteEntry(String name) {
            synchronized (keys) { material.remove(keys.remove(name)); }
        }
        public Enumeration<String> engineAliases() {
            synchronized (keys) { return Collections.enumeration(new ArrayList<>(keys.keySet())); }
        }
        public boolean engineContainsAlias(String name) {
            synchronized (keys) { return keys.containsKey(name); }
        }
        public Date engineGetCreationDate(String name) {
            synchronized (keys) { return keys.containsKey(name) ? new Date(keys.get(name).created) : null; }
        }
        public int engineSize() { synchronized (keys) { return keys.size(); } }
        public boolean engineIsKeyEntry(String name) { return engineContainsAlias(name); }
        public boolean engineIsCertificateEntry(String name) { return false; }
        public String engineGetCertificateAlias(Certificate c) { return null; }
        public Certificate engineGetCertificate(String name) { return null; }
        public Certificate[] engineGetCertificateChain(String name) { return null; }
        public void engineSetCertificateEntry(String name, Certificate c) throws KeyStoreException { throw new KeyStoreException(); }
        public void engineSetKeyEntry(String name, byte[] key, Certificate[] chain) throws KeyStoreException { throw new KeyStoreException(); }
        public void engineSetKeyEntry(String name, Key key, char[] pass, Certificate[] chain) throws KeyStoreException { throw new KeyStoreException(); }
    }
    public static final class Generate extends KeyGeneratorSpi {
        private String alias;
        protected void engineInit(SecureRandom rng) { throw new InvalidParameterException(); }
        protected void engineInit(int size, SecureRandom rng) { throw new InvalidParameterException(); }
        protected void engineInit(AlgorithmParameterSpec spec, SecureRandom rng)
                throws InvalidAlgorithmParameterException {
            alias = null;
            try {
                Class<?> c = Class.forName("android.security.keystore.KeyGenParameterSpec");
                if (!c.isInstance(spec) || (Integer)c.getMethod("getKeySize").invoke(spec) != 256
                        || (Integer)c.getMethod("getPurposes").invoke(spec) != 3
                        || !Arrays.equals(new String[]{"GCM"}, (String[])c.getMethod("getBlockModes").invoke(spec))
                        || !Arrays.equals(new String[]{"NoPadding"}, (String[])c.getMethod("getEncryptionPaddings").invoke(spec)))
                    throw new InvalidAlgorithmParameterException("Expected 256-bit AES-GCM");
                for (String flag : new String[]{"isUserAuthenticationRequired","isStrongBoxBacked",
                        "isUnlockedDeviceRequired","isUserConfirmationRequired","isUserPresenceRequired"})
                    if ((Boolean)c.getMethod(flag).invoke(spec)) throw new InvalidAlgorithmParameterException(flag);
                for (String field : new String[]{"getKeyValidityStart","getKeyValidityForOriginationEnd",
                        "getKeyValidityForConsumptionEnd","getAttestationChallenge"})
                    if (c.getMethod(field).invoke(spec) != null) throw new InvalidAlgorithmParameterException(field);
                String name = (String)c.getMethod("getKeystoreAlias").invoke(spec);
                if (name.isEmpty() || name.length() > 128) throw new InvalidAlgorithmParameterException();
                alias = name;
            } catch (ReflectiveOperationException e) { throw new InvalidAlgorithmParameterException(e); }
        }
        protected SecretKey engineGenerateKey() {
            if (alias == null) throw new IllegalStateException();
            try {
                KeyGenerator generator = KeyGenerator.getInstance("AES", "AndroidOpenSSL");
                generator.init(256);
                SecretKey key = generator.generateKey();
                synchronized (keys) {
                    if (keys.size() >= 16 || keys.containsKey(alias)) throw new ProviderException("Refusing replacement");
                    Handle h = new Handle();
                    keys.put(alias, h);
                    material.put(h, key);
                    return h;
                }
            } catch (GeneralSecurityException e) { throw new ProviderException(e); }
        }
    }
    public static final class Gcm extends CipherSpi {
        private Cipher delegate;
        protected void engineSetMode(String mode) throws NoSuchAlgorithmException {
            if (!"GCM".equalsIgnoreCase(mode)) throw new NoSuchAlgorithmException();
        }
        protected void engineSetPadding(String padding) throws NoSuchPaddingException {
            if (!"NoPadding".equalsIgnoreCase(padding)) throw new NoSuchPaddingException();
        }
        protected int engineGetBlockSize() { return 16; }
        protected int engineGetOutputSize(int n) { return delegate.getOutputSize(n); }
        protected byte[] engineGetIV() { return delegate == null ? null : delegate.getIV(); }
        protected AlgorithmParameters engineGetParameters() { return delegate == null ? null : delegate.getParameters(); }
        protected void engineInit(int mode, Key key, SecureRandom rng) throws InvalidKeyException {
            try { engineInit(mode, key, (AlgorithmParameterSpec)null, rng); }
            catch (InvalidAlgorithmParameterException e) { throw new InvalidKeyException(e); }
        }
        protected void engineInit(int mode, Key key, AlgorithmParameters params, SecureRandom rng)
                throws InvalidKeyException, InvalidAlgorithmParameterException {
            try { engineInit(mode, key, params == null ? null : params.getParameterSpec(GCMParameterSpec.class), rng); }
            catch (java.security.spec.InvalidParameterSpecException e) { throw new InvalidAlgorithmParameterException(e); }
        }
        protected void engineInit(int mode, Key key, AlgorithmParameterSpec params, SecureRandom rng)
                throws InvalidKeyException, InvalidAlgorithmParameterException {
            delegate = null;
            SecretKey real;
            synchronized (keys) { real = material.get(key); }
            if (real == null) throw new InvalidKeyException();
            try { delegate = Cipher.getInstance("AES/GCM/NoPadding", "AndroidOpenSSL"); }
            catch (GeneralSecurityException e) { throw new InvalidKeyException(e); }
            if (mode == Cipher.ENCRYPT_MODE && params == null) delegate.init(mode, real);
            else if (mode == Cipher.DECRYPT_MODE && params instanceof GCMParameterSpec
                    && ((GCMParameterSpec)params).getTLen() == 128) delegate.init(mode, real, params);
            else throw new InvalidAlgorithmParameterException("Unsupported AES-GCM parameters");
        }
        protected void engineUpdateAAD(byte[] src, int off, int len) { delegate.updateAAD(src, off, len); }
        protected byte[] engineUpdate(byte[] src, int off, int len) { return delegate.update(src, off, len); }
        protected int engineUpdate(byte[] src, int off, int len, byte[] out, int start) throws ShortBufferException {
            return delegate.update(src, off, len, out, start);
        }
        protected byte[] engineDoFinal(byte[] src, int off, int len) throws IllegalBlockSizeException, BadPaddingException {
            return src == null ? delegate.doFinal() : delegate.doFinal(src, off, len);
        }
        protected int engineDoFinal(byte[] src, int off, int len, byte[] out, int start)
                throws IllegalBlockSizeException, BadPaddingException, ShortBufferException {
            return src == null ? delegate.doFinal(out, start) : delegate.doFinal(src, off, len, out, start);
        }
    }
}
