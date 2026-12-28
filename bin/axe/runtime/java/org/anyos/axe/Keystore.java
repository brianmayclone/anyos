package org.anyos.axe;

import android.hardware.security.keymint.*;
import android.os.Parcel;
import android.os.ServiceSpecificException;
import android.system.keystore2.*;
import java.io.*;
import java.math.BigInteger;
import java.security.*;
import java.security.spec.*;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Date;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import javax.crypto.Cipher;
import javax.crypto.KeyAgreement;
import javax.crypto.Mac;
import javax.crypto.spec.*;

/**
 * The key store behind "AndroidKeyStore". Keys belong to one app and are
 * reported as software keys: there is no separate secure hardware.
 */
final class Keystore {
    private static final File DIR = new File("/data/misc/axe/keystore");
    private static final int NOT_FOUND = 7, INVALID = 20;
    private static final int VERIFICATION_FAILED = -30, UNSUPPORTED_ALGORITHM = -4, UNAVAILABLE = -68, UNIMPLEMENTED = -100;
    private static final String[] DIGEST = {"NONE", "MD5", "SHA1", "SHA224", "SHA256", "SHA384", "SHA512"};
    private static final String[] MD = {"", "MD5", "SHA-1", "SHA-224", "SHA-256", "SHA-384", "SHA-512"};

    static void install() {
        Services.add("android.system.keystore2.IKeystoreService", new Keystore());
        Services.add("android.system.keystore2.IKeystoreSecurityLevel", new Level());
        android.security.keystore2.AndroidKeyStoreProvider.install();
    }

    static final class Entry {
        String alias;
        long id, time;
        byte[] secret, certificate, chain;
        KeyParameter[] parameters;

        int algorithm() { return number(parameters, Tag.ALGORITHM, 0); }
        PrivateKey key() throws GeneralSecurityException {
            return KeyFactory.getInstance(algorithm() == Algorithm.RSA ? "RSA" : "EC").generatePrivate(new PKCS8EncodedKeySpec(secret));
        }
        KeyMetadata metadata() {
            KeyMetadata m = new KeyMetadata();
            m.key = new KeyDescriptor();
            m.key.domain = Domain.KEY_ID;
            m.key.nspace = id;
            m.keySecurityLevel = SecurityLevel.SOFTWARE;
            m.certificate = certificate;
            m.certificateChain = chain;
            m.modificationTimeMs = time;
            m.authorizations = new Authorization[parameters.length];
            for (int i = 0; i < parameters.length; i++) {
                m.authorizations[i] = new Authorization();
                m.authorizations[i].securityLevel = SecurityLevel.SOFTWARE;
                m.authorizations[i].keyParameter = parameters[i];
            }
            return m;
        }
    }

    private static final Map<String, Entry> entries = new TreeMap<>();
    static { load(); }

    // Storage: one private file per key, replaced as a whole.
    private static File file(Entry e) { return new File(DIR, Long.toHexString(e.id)); }
    private static void bytes(DataOutputStream o, byte[] b) throws IOException {
        o.writeInt(b == null ? -1 : b.length);
        if (b != null) o.write(b);
    }
    private static byte[] bytes(DataInputStream i) throws IOException {
        int n = i.readInt();
        if (n < 0) return null;
        byte[] b = new byte[n];
        i.readFully(b);
        return b;
    }
    private static void save(Entry e) {
        DIR.mkdirs();
        File next = new File(DIR, "next");
        try (FileOutputStream f = new FileOutputStream(next); DataOutputStream o = new DataOutputStream(f)) {
            android.system.Os.fchmod(f.getFD(), 0600);
            o.writeInt(1);
            o.writeUTF(e.alias);
            o.writeLong(e.id);
            o.writeLong(e.time);
            bytes(o, e.secret);
            bytes(o, e.certificate);
            bytes(o, e.chain);
            o.writeInt(e.parameters.length);
            for (KeyParameter p : e.parameters) {
                o.writeInt(p.tag);
                int type = p.value.getTag();
                o.writeInt(type);
                Parcel parcel = Parcel.obtain();
                p.value.writeToParcel(parcel, 0);
                parcel.setDataPosition(4);
                if (type == KeyParameterValue.blob) bytes(o, parcel.createByteArray());
                else if (type == KeyParameterValue.longInteger || type == KeyParameterValue.dateTime) o.writeLong(parcel.readLong());
                else o.writeInt(parcel.readInt());
                parcel.recycle();
            }
            f.getFD().sync();
        } catch (IOException | android.system.ErrnoException x) { throw new ServiceSpecificException(4, x.toString()); }
        if (!next.renameTo(file(e))) throw new ServiceSpecificException(4, "The key cannot be stored");
    }
    private static void load() {
        File[] files = DIR.listFiles();
        if (files != null) for (File f : files) {
            if (f.getName().equals("next")) continue;
            try (DataInputStream i = new DataInputStream(new BufferedInputStream(new FileInputStream(f)))) {
                if (i.readInt() != 1) continue;
                Entry e = new Entry();
                e.alias = i.readUTF();
                e.id = i.readLong();
                e.time = i.readLong();
                e.secret = bytes(i);
                e.certificate = bytes(i);
                e.chain = bytes(i);
                e.parameters = new KeyParameter[i.readInt()];
                for (int n = 0; n < e.parameters.length; n++) {
                    KeyParameter p = e.parameters[n] = new KeyParameter();
                    p.tag = i.readInt();
                    int type = i.readInt();
                    Parcel parcel = Parcel.obtain();
                    parcel.writeInt(type);
                    if (type == KeyParameterValue.blob) parcel.writeByteArray(bytes(i));
                    else if (type == KeyParameterValue.longInteger || type == KeyParameterValue.dateTime) parcel.writeLong(i.readLong());
                    else parcel.writeInt(i.readInt());
                    parcel.setDataPosition(0);
                    p.value = KeyParameterValue.CREATOR.createFromParcel(parcel);
                    parcel.recycle();
                }
                entries.put(e.alias, e);
            } catch (IOException | RuntimeException x) { android.util.Log.w("AXE", "A stored key is unreadable", x); }
        }
    }

    static Entry find(KeyDescriptor d) {
        synchronized (entries) {
            if (d.domain == Domain.APP) {
                Entry e = entries.get(d.alias);
                if (e != null) return e;
            } else if (d.domain == Domain.KEY_ID) {
                for (Entry e : entries.values()) if (e.id == d.nspace) return e;
            }
        }
        throw new ServiceSpecificException(NOT_FOUND, "No such key");
    }

    // Parameters
    static KeyParameter find(KeyParameter[] list, int tag) {
        for (KeyParameter p : list) if (p.tag == tag) return p;
        return null;
    }
    static int number(KeyParameter[] list, int tag, int other) {
        KeyParameter p = find(list, tag);
        if (p == null) return other;
        switch (p.value.getTag()) {
            case KeyParameterValue.algorithm: return p.value.getAlgorithm();
            case KeyParameterValue.blockMode: return p.value.getBlockMode();
            case KeyParameterValue.paddingMode: return p.value.getPaddingMode();
            case KeyParameterValue.digest: return p.value.getDigest();
            case KeyParameterValue.ecCurve: return p.value.getEcCurve();
            case KeyParameterValue.keyPurpose: return p.value.getKeyPurpose();
            case KeyParameterValue.integer: return p.value.getInteger();
            default: return other;
        }
    }
    static byte[] blob(KeyParameter[] list, int tag) {
        KeyParameter p = find(list, tag);
        return p == null ? null : p.value.getBlob();
    }
    static KeyParameter parameter(int tag, KeyParameterValue value) {
        KeyParameter p = new KeyParameter();
        p.tag = tag;
        p.value = value;
        return p;
    }
    static ServiceSpecificException failure(GeneralSecurityException e) {
        return new ServiceSpecificException(e instanceof javax.crypto.AEADBadTagException ? VERIFICATION_FAILED
                : e instanceof javax.crypto.BadPaddingException ? -38 : e instanceof javax.crypto.IllegalBlockSizeException ? -21
                : e instanceof InvalidKeyException ? -6 : -1000, String.valueOf(e.getMessage()));
    }

    // IKeystoreService
    IKeystoreSecurityLevel getSecurityLevel(int level) {
        if (level == SecurityLevel.STRONGBOX) throw new ServiceSpecificException(UNAVAILABLE, "There is no secure element");
        return Services.local(IKeystoreSecurityLevel.class);
    }
    KeyEntryResponse getKeyEntry(KeyDescriptor d) {
        KeyEntryResponse r = new KeyEntryResponse();
        r.metadata = find(d).metadata();
        r.iSecurityLevel = Services.local(IKeystoreSecurityLevel.class);
        return r;
    }
    void updateSubcomponent(KeyDescriptor d, byte[] certificate, byte[] chain) {
        synchronized (entries) {
            Entry e;
            try { e = find(d); }
            catch (ServiceSpecificException x) {
                if (d.domain != Domain.APP || certificate == null && chain == null) throw x;
                e = new Entry();  // A certificate without a key.
                e.alias = d.alias;
                e.id = new SecureRandom().nextLong();
                e.parameters = new KeyParameter[0];
                entries.put(e.alias, e);
            }
            e.certificate = certificate;
            e.chain = chain;
            e.time = System.currentTimeMillis();
            save(e);
        }
    }
    KeyDescriptor[] listEntries(int domain, long space) { return listEntriesBatched(domain, space, null); }
    KeyDescriptor[] listEntriesBatched(int domain, long space, String after) {
        List<KeyDescriptor> l = new ArrayList<>();
        synchronized (entries) {
            for (String alias : entries.keySet()) if (after == null || alias.compareTo(after) > 0) {
                KeyDescriptor d = new KeyDescriptor();
                d.domain = domain;
                d.nspace = space;
                d.alias = alias;
                l.add(d);
            }
        }
        return l.toArray(new KeyDescriptor[0]);
    }
    int getNumberOfEntries(int domain, long space) { return entries.size(); }
    void deleteKey(KeyDescriptor d) { remove(d); }
    static void remove(KeyDescriptor d) {
        synchronized (entries) {
            Entry e = find(d);
            entries.remove(e.alias);
            file(e).delete();
        }
    }

    /** An AES key for GCM that the app made under another key store, see Saved. */
    static void adopt(String alias, long created, byte[] secret) {
        KeyDescriptor d = new KeyDescriptor();
        d.domain = Domain.APP;
        d.alias = alias;
        Entry e = Level.entry(d, new KeyParameter[] {
                parameter(Tag.ALGORITHM, KeyParameterValue.algorithm(Algorithm.AES)),
                parameter(Tag.KEY_SIZE, KeyParameterValue.integer(secret.length * 8)),
                parameter(Tag.PURPOSE, KeyParameterValue.keyPurpose(KeyPurpose.ENCRYPT)),
                parameter(Tag.PURPOSE, KeyParameterValue.keyPurpose(KeyPurpose.DECRYPT)),
                parameter(Tag.BLOCK_MODE, KeyParameterValue.blockMode(BlockMode.GCM)),
                parameter(Tag.PADDING, KeyParameterValue.paddingMode(PaddingMode.NONE)),
                parameter(Tag.MIN_MAC_LENGTH, KeyParameterValue.integer(128)),
                parameter(Tag.NO_AUTH_REQUIRED, KeyParameterValue.boolValue(true))}, KeyOrigin.GENERATED);
        e.secret = secret;
        e.time = created;
        Level.store(e);
    }

    static final class Level {
        void deleteKey(KeyDescriptor d) { remove(d); }

        KeyMetadata generateKey(KeyDescriptor d, KeyDescriptor attest, KeyParameter[] list, int flags, byte[] entropy) {
            try {
                SecureRandom random = new SecureRandom();
                int size = number(list, Tag.KEY_SIZE, 0), algorithm = number(list, Tag.ALGORITHM, 0);
                Entry e = entry(d, list, KeyOrigin.GENERATED);
                switch (algorithm) {
                    case Algorithm.AES: case Algorithm.HMAC: case Algorithm.TRIPLE_DES:
                        e.secret = new byte[algorithm == Algorithm.TRIPLE_DES ? 24 : size / 8];
                        random.nextBytes(e.secret);
                        break;
                    case Algorithm.RSA: case Algorithm.EC:
                        boolean rsa = algorithm == Algorithm.RSA;
                        KeyPairGenerator g = KeyPairGenerator.getInstance(rsa ? "RSA" : "EC", "AndroidOpenSSL");
                        KeyParameter exponent = find(list, Tag.RSA_PUBLIC_EXPONENT);
                        if (rsa) g.initialize(new RSAKeyGenParameterSpec(size, exponent == null ? RSAKeyGenParameterSpec.F4
                                : BigInteger.valueOf(exponent.value.getLongInteger())));
                        else g.initialize(new ECGenParameterSpec(curve(list, size)));
                        KeyPair pair = g.generateKeyPair();
                        e.secret = pair.getPrivate().getEncoded();
                        e.certificate = certificate(pair, list, rsa);
                        break;
                    default: throw new ServiceSpecificException(UNSUPPORTED_ALGORITHM, "Unknown algorithm");
                }
                return store(e);
            } catch (GeneralSecurityException x) { throw failure(x); }
        }
        KeyMetadata importKey(KeyDescriptor d, KeyDescriptor attest, KeyParameter[] list, int flags, byte[] data) {
            Entry e = entry(d, list, KeyOrigin.IMPORTED);
            e.secret = data.clone();
            if (find(e.parameters, Tag.KEY_SIZE) == null && (e.algorithm() == Algorithm.AES || e.algorithm() == Algorithm.HMAC)) {
                e.parameters = Arrays.copyOf(e.parameters, e.parameters.length + 1);
                e.parameters[e.parameters.length - 1] = parameter(Tag.KEY_SIZE, KeyParameterValue.integer(data.length * 8));
            }
            return store(e);
        }
        KeyMetadata importWrappedKey(KeyDescriptor d, KeyDescriptor w, byte[] mask, KeyParameter[] list, AuthenticatorSpec[] a) {
            throw new ServiceSpecificException(UNIMPLEMENTED, "Wrapped keys are not supported");
        }
        private static Entry entry(KeyDescriptor d, KeyParameter[] list, int origin) {
            if (d.domain != Domain.APP || d.alias == null) throw new ServiceSpecificException(INVALID, "Keys need a name");
            List<KeyParameter> kept = new ArrayList<>();
            for (KeyParameter p : list) switch (p.tag) {
                case Tag.CERTIFICATE_SUBJECT: case Tag.CERTIFICATE_SERIAL: case Tag.CERTIFICATE_NOT_BEFORE:
                case Tag.CERTIFICATE_NOT_AFTER: case Tag.ATTESTATION_CHALLENGE: case Tag.APPLICATION_ID: case Tag.APPLICATION_DATA: break;
                default: kept.add(p);
            }
            kept.add(parameter(Tag.ORIGIN, KeyParameterValue.origin(origin)));
            kept.add(parameter(Tag.CREATION_DATETIME, KeyParameterValue.dateTime(System.currentTimeMillis())));
            Entry e = new Entry();
            e.alias = d.alias;
            e.id = new SecureRandom().nextLong();
            e.time = System.currentTimeMillis();
            e.parameters = kept.toArray(new KeyParameter[0]);
            return e;
        }
        private static KeyMetadata store(Entry e) {
            synchronized (entries) {
                save(e);
                Entry old = entries.put(e.alias, e);
                if (old != null) file(old).delete();
            }
            return e.metadata();
        }
        private static String curve(KeyParameter[] list, int size) {
            switch (number(list, Tag.EC_CURVE, -1)) {
                case EcCurve.P_224: return "secp224r1";
                case EcCurve.P_256: return "secp256r1";
                case EcCurve.P_384: return "secp384r1";
                case EcCurve.P_521: return "secp521r1";
                case EcCurve.CURVE_25519: throw new ServiceSpecificException(-61, "Curve 25519 is not supported");
                default: return "secp" + (size == 0 ? 256 : size) + "r1";
            }
        }
        @SuppressWarnings("deprecation")
        private static byte[] certificate(KeyPair pair, KeyParameter[] list, boolean rsa) throws GeneralSecurityException {
            com.android.internal.org.bouncycastle.x509.X509V3CertificateGenerator g = new com.android.internal.org.bouncycastle.x509.X509V3CertificateGenerator();
            byte[] subject = blob(list, Tag.CERTIFICATE_SUBJECT), serial = blob(list, Tag.CERTIFICATE_SERIAL);
            javax.security.auth.x500.X500Principal name = subject == null
                    ? new javax.security.auth.x500.X500Principal("CN=fake") : new javax.security.auth.x500.X500Principal(subject);
            KeyParameter from = find(list, Tag.CERTIFICATE_NOT_BEFORE), to = find(list, Tag.CERTIFICATE_NOT_AFTER);
            g.setSubjectDN(name);
            g.setIssuerDN(name);
            BigInteger number = serial == null ? BigInteger.ONE : new BigInteger(serial);
            g.setSerialNumber(number.signum() > 0 ? number : BigInteger.ONE);
            g.setNotBefore(new Date(from == null ? 0 : from.value.getDateTime()));
            g.setNotAfter(new Date(to == null ? 2461449600000L : to.value.getDateTime()));
            g.setPublicKey(pair.getPublic());
            g.setSignatureAlgorithm(rsa ? "SHA256withRSA" : "SHA256withECDSA");
            return g.generate(pair.getPrivate()).getEncoded();
        }

        CreateOperationResponse createOperation(KeyDescriptor d, KeyParameter[] list, boolean forced) {
            Entry e = find(d);
            int purpose = number(list, Tag.PURPOSE, -1);
            boolean allowed = false;
            for (KeyParameter p : e.parameters) if (p.tag == Tag.PURPOSE && p.value.getKeyPurpose() == purpose) allowed = true;
            if (!allowed) throw new ServiceSpecificException(-3, "The key does not allow this use");
            try {
                Operation o = new Operation(e, purpose, list);
                CreateOperationResponse r = new CreateOperationResponse();
                r.iOperation = Services.bind(IKeystoreOperation.class, o);
                if (o.nonce != null) {
                    r.parameters = new KeyParameters();
                    r.parameters.keyParameter = new KeyParameter[] {parameter(Tag.NONCE, KeyParameterValue.blob(o.nonce))};
                }
                return r;
            } catch (GeneralSecurityException x) { throw failure(x); }
        }
    }

    static final class Operation {
        private Cipher cipher;
        private Signature signature;
        private Mac mac;
        private KeyAgreement agreement;
        private int length;
        private boolean verify;
        byte[] nonce;

        Operation(Entry e, int purpose, KeyParameter[] list) throws GeneralSecurityException {
            int digest = number(list, Tag.DIGEST, 0), padding = number(list, Tag.PADDING, PaddingMode.NONE);
            int mode = number(list, Tag.BLOCK_MODE, BlockMode.ECB), algorithm = e.algorithm();
            verify = purpose == KeyPurpose.VERIFY;
            if (algorithm == Algorithm.HMAC) {
                String name = "Hmac" + DIGEST[digest == 0 ? number(e.parameters, Tag.DIGEST, 4) : digest];
                mac = Mac.getInstance(name, "AndroidOpenSSL");
                mac.init(new SecretKeySpec(e.secret, name));
                length = number(list, Tag.MAC_LENGTH, mac.getMacLength() * 8) / 8;
            } else if (algorithm == Algorithm.AES || algorithm == Algorithm.TRIPLE_DES) {
                String name = algorithm == Algorithm.AES ? "AES" : "DESede";
                String m = mode == BlockMode.GCM ? "GCM" : mode == BlockMode.CBC ? "CBC" : mode == BlockMode.CTR ? "CTR" : "ECB";
                cipher = Cipher.getInstance(name + "/" + m + (padding == PaddingMode.PKCS7 ? "/PKCS5Padding" : "/NoPadding"), "AndroidOpenSSL");
                nonce = blob(list, Tag.NONCE);
                if (nonce == null && mode != BlockMode.ECB) {
                    nonce = new byte[mode == BlockMode.GCM ? 12 : cipher.getBlockSize()];
                    new SecureRandom().nextBytes(nonce);
                }
                AlgorithmParameterSpec spec = mode == BlockMode.ECB ? null : mode == BlockMode.GCM
                        ? new GCMParameterSpec(number(list, Tag.MAC_LENGTH, 128), nonce) : new IvParameterSpec(nonce);
                cipher.init(purpose == KeyPurpose.ENCRYPT ? Cipher.ENCRYPT_MODE : Cipher.DECRYPT_MODE, new SecretKeySpec(e.secret, name), spec);
            } else if (purpose == KeyPurpose.AGREE_KEY) {
                agreement = KeyAgreement.getInstance("ECDH", "AndroidOpenSSL");
                agreement.init(e.key());
            } else if (purpose == KeyPurpose.SIGN && padding == PaddingMode.NONE && algorithm == Algorithm.RSA || purpose == KeyPurpose.DECRYPT) {
                boolean oaep = padding == PaddingMode.RSA_OAEP;
                cipher = Cipher.getInstance("RSA/ECB/" + (oaep ? "OAEPPadding" : padding == PaddingMode.RSA_PKCS1_1_5_ENCRYPT ? "PKCS1Padding" : "NoPadding"), "AndroidOpenSSL");
                if (oaep) cipher.init(Cipher.DECRYPT_MODE, e.key(), new OAEPParameterSpec(MD[digest], "MGF1",
                        new MGF1ParameterSpec(MD[number(list, Tag.RSA_OAEP_MGF_DIGEST, Digest.SHA1)]), PSource.PSpecified.DEFAULT));
                else cipher.init(Cipher.DECRYPT_MODE, e.key());
            } else if (purpose == KeyPurpose.SIGN) {
                signature = Signature.getInstance(DIGEST[digest] + "with" + (algorithm == Algorithm.EC ? "ECDSA"
                        : padding == PaddingMode.RSA_PSS ? "RSA/PSS" : "RSA"), "AndroidOpenSSL");
                signature.initSign(e.key());
            } else throw new ServiceSpecificException(-2, "Unsupported use");
        }
        synchronized void updateAad(byte[] data) { cipher.updateAAD(data); }
        synchronized byte[] update(byte[] data) {
            try {
                if (mac != null) mac.update(data);
                else if (signature != null) signature.update(data);
                else if (cipher != null) return cipher.update(data);
                return null;
            } catch (GeneralSecurityException x) { throw failure(x); }
        }
        synchronized byte[] finish(byte[] data, byte[] expected) {
            try {
                if (agreement != null) {
                    agreement.doPhase(KeyFactory.getInstance("EC").generatePublic(new X509EncodedKeySpec(data)), true);
                    return agreement.generateSecret();
                }
                if (cipher != null) return data == null ? cipher.doFinal() : cipher.doFinal(data);
                if (data != null) update(data);
                if (signature != null) return signature.sign();
                byte[] tag = Arrays.copyOf(mac.doFinal(), length);
                if (!verify) return tag;
                if (expected == null || !MessageDigest.isEqual(tag, Arrays.copyOf(expected, expected.length)))
                    throw new ServiceSpecificException(VERIFICATION_FAILED, "The code does not match");
                return null;
            } catch (GeneralSecurityException x) { throw failure(x); }
        }
        void abort() {}
    }
    private Keystore() {}
}
