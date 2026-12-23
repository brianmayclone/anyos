#!/usr/bin/env python3
"""Generate wpa_core's own deterministic Personal and OWE test corpus.

Python 3 and cryptography >= 46. This tool uses only its inputs below.
All key material is public test data. Never use these values on a network.
"""
import argparse
import hashlib
import hmac
import struct
from pathlib import Path

from cryptography.hazmat.decrepit.ciphers.algorithms import ARC4
from cryptography.hazmat.primitives import cmac
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms
from cryptography.hazmat.primitives.hashes import SHA256
from cryptography.hazmat.primitives.kdf.hkdf import HKDF, HKDFExpand
from cryptography.hazmat.primitives.keywrap import aes_key_wrap

OUTPUT = Path(__file__).resolve().parents[1] / "tests/vectors.txt"


def sample(label, size=32):
    return hashlib.shake_256(b"wpa_core/test/v1/" + label.encode()).digest(size)


STA = bytes.fromhex("02ca11ab1e01")
AP = bytes.fromhex("06decafbad02")
ROAM_AP = bytes.fromhex("0a1234567890")
PMK = sample("master")
SNONCE = sample("station")
ANONCE = sample("access point")
ROAM_ANONCE = sample("second access point")
ROAM_RSNXE = bytes.fromhex("f4022100")
INITIAL_RSC = bytes.fromhex("5634120000000000")
ROTATED_RSC = bytes.fromhex("9876050403020000")
RSN = bytes.fromhex("000fac")
MIC_START = 81


def ptk(pmk, length, ap, snonce, anonce):
    # IEEE 802.11 J.7, PRF-384 or PRF-512.
    addresses = min(STA, ap) + max(STA, ap)
    nonces = min(snonce, anonce) + max(snonce, anonce)
    prefix = b"Pairwise key expansion\0" + addresses + nonces
    blocks = [hmac.digest(pmk, prefix + bytes([n]), "sha1") for n in range(4)]
    return b"".join(blocks)[:length]


def element(tag, payload):
    return bytes([tag, len(payload)]) + payload


def gtk_element(key, index):
    return element(221, RSN + bytes([1, index, 0]) + key)


def sha256_kdf(key, label, context, size):
    data = label + context + struct.pack("<H", size * 8)
    return b"".join(hmac.digest(key, struct.pack("<H", i) + data, "sha256")
                    for i in range(1, 1 + (size + 31) // 32))[:size]


# Reference arithmetic on fixed, public P-256 test points only. This is variable time.
P = 0xffffffff00000001000000000000000000000000ffffffffffffffffffffffff
B = 0x5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b
Q = 0xffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551


def coord(n):
    return n.to_bytes(32, "big")


def point(x, sign):
    y2 = (x**3 - 3*x + B) % P
    y = pow(y2, (P + 1) // 4, P)
    if x < P and y*y % P == y2:
        return x, y if (y ^ sign) & 1 == 0 else P - y
    return None


def add_points(left, right):
    x, y = left
    u, v = right
    slope = (3*x*x - 3) * pow(2*y, -1, P) if left == right else (v-y) * pow(u-x, -1, P)
    a = (slope**2 - x - u) % P
    return a, (slope * (x - a) - y) % P


def multiply(n, base):
    result = base
    for bit in bin(n)[3:]:
        result = add_points(result, result)
        if bit == "1":
            result = add_points(result, base)
    return result


def password_element(direct, ssid, password, ap):
    macs = max(STA, ap) + min(STA, ap)
    if direct:
        seed = hmac.digest(ssid, password, "sha256")

        def sswu(label):
            uniform = HKDFExpand(SHA256(), 48, b"SAE Hash to Element " + label).derive(seed)
            u = int.from_bytes(uniform, "big") % P
            t = -10 * u**2 % P
            x = B * pow(3, -1, P) * (1 + pow(t*t + t, -1, P)) % P
            return point(x, u) or point(t*x % P, u)

        pt = add_points(sswu(b"u1 P1"), sswu(b"u2 P2"))
        val = int.from_bytes(hmac.digest(bytes(32), macs, "sha256"), "big") % (Q - 1) + 1
        return multiply(val, pt)
    for i in range(1, 51):
        seed = hmac.digest(macs, password + bytes([i]), "sha256")
        x = sha256_kdf(seed, b"SAE Hunting and Pecking", coord(P), 32)
        candidate = point(int.from_bytes(x, "big"), seed[-1])
        if candidate:
            return candidate
    raise ValueError("no point in fixture")


def sae_exchange(name, direct, ap):
    ssid, password = b"wpa_core test", b"synthetic passphrase"
    pwe = password_element(direct, ssid, password, ap)
    values = {label: sample(name + "/" + label)
              for label in ("sta_rand", "sta_mask", "ap_rand", "ap_mask")}
    a, m, b, n = [int.from_bytes(v, "big") for v in values.values()]
    assert all(1 < k < Q for k in (a, m, b, n, (a+m) % Q, (b+n) % Q))

    def commit(rand, mask):
        x, y = multiply(Q - mask, pwe)
        return coord((rand + mask) % Q) + coord(x) + coord(y)

    # Compute the shared secret independently using both private values.
    x, _ = multiply(a*b % Q, pwe)
    context = coord((a + m + b + n) % Q)
    seed = hmac.digest(bytes(32), coord(x), "sha256")
    material = sha256_kdf(seed, b"SAE KCK and PMK", context, 64)
    first, second = commit(a, m), commit(b, n)
    for who, own, peer in [("sta", first, second), ("ap", second, first)]:
        values[who + "_commit"] = b"\x13\x00" + own
        values[who + "_confirm"] = b"\x01\x00" + hmac.digest(
            material[:32], b"\x01\x00" + own + peer, "sha256")
    values.update(ssid=ssid, password=password, pmk=material[32:], pmkid=context[:16])
    return values


def owe_exchange(name):
    # RFC 8110 sections 4.3 and 4.4. The fixed labels exercise leading zero
    # octets in both the station public key and the shared secret.
    client_index, ap_index = (757, 55) if name == "owe" else (36, 217)
    private = sample(f"{name}/station/{client_index}")
    client = ec.derive_private_key(int.from_bytes(private, "big"), ec.SECP256R1())
    peer = ec.derive_private_key(int.from_bytes(sample(f"{name}/ap/{ap_index}"), "big"),
                                 ec.SECP256R1())
    c = coord(client.public_key().public_numbers().x)
    a = coord(peer.public_key().public_numbers().x)
    group = struct.pack("<H", 19)
    shared = peer.exchange(ec.ECDH(), client.public_key())
    assert c[0] == shared[0] == 0
    pmk = HKDF(SHA256(), length=32, salt=c + a + group, info=b"OWE Key Generation").derive(shared)
    return dict(private=private, pmk=pmk, pmkid=hashlib.sha256(c + a).digest()[:16],
                request_dh=element(255, b"\x20" + group + c),
                response_dh=element(255, b"\x20" + group + a))


class Suite:
    def __init__(self, name, *, legacy=False, tkip=False, pmk=PMK, ap=AP, attempt=0):
        self.name = name
        self.roam = ap == ROAM_AP
        self.legacy = legacy
        self.tkip = tkip
        self.akm = None
        self.descriptor = 1 if tkip else 2
        self.width = 32 if tkip else 16
        # Match the test nonce callback across successive associations.
        self.snonce = bytes([SNONCE[0] ^ attempt]) + SNONCE[1:]
        self.anonce = ROAM_ANONCE if self.roam else ANONCE
        self.derived = ptk(pmk, 32 + self.width, ap, self.snonce, self.anonce)
        self.initial = sample(self.name + "/initial", self.width)
        self.rotation = sample(self.name + "/rotation", self.width)

    def ie(self, *, ap=False, transition=False):
        oui = bytes.fromhex("0050f2") if self.legacy else RSN
        cipher = oui + bytes([2 if self.tkip else 4])
        akms = [oui + b"\x02"]
        if transition:
            akms.append(oui + b"\x08")
        body = struct.pack("<H4sH4sH", 1, cipher, 1, cipher, len(akms)) + b"".join(akms)
        if self.legacy:
            return element(221, oui + b"\x01" + body + (b"\x0c\0" if ap else b""))
        caps = 0x84 if transition else (0x0c if ap else 0)
        return element(48, body + struct.pack("<H", caps))

    def wrap(self, data, iv):
        kek = self.derived[16:32]
        if self.tkip:
            encrypt = Cipher(ARC4(iv + kek), mode=None).encryptor()
            return encrypt.update(bytes(256) + data)[256:] + encrypt.finalize()
        return aes_key_wrap(kek, data + b"\xdd".ljust((-len(data)) % 8, b"\0")
                            if len(data) % 8 else data)

    def frame(self, bits, counter, length, *, nonce=bytes(32), data=b"", protect=False,
              rsc=bytes(8), version=2):
        iv = sample(f"{self.name}/iv/{counter}", 16) if self.tkip and protect else bytes(16)
        if protect:
            data = self.wrap(data, iv)
        info = bits | self.descriptor
        header = struct.pack(">BBHBHHQ32s16s8s8x16xH", version, 3, 95 + len(data),
                             254 if self.legacy else 2, info, length, counter,
                             nonce, iv, rsc, len(data))
        packet = bytearray(header + data)
        if info & 0x100:
            if self.akm == 18:
                mic = hmac.digest(self.derived[:16], packet, "sha256")
            elif self.descriptor in (0, 3):
                mac = cmac.CMAC(algorithms.AES(self.derived[:16]))
                mac.update(bytes(packet))
                mic = mac.finalize()
            else:
                digest = "md5" if self.tkip else "sha1"
                mic = hmac.digest(self.derived[:16], packet, digest)
            packet[MIC_START:MIC_START + 16] = mic[:16]
        return packet

    def m3(self, plaintext):
        return self.frame(0x1c8 if self.legacy else 0x13c8, 2, self.width,
                          nonce=self.anonce, data=plaintext, protect=not self.legacy,
                          rsc=INITIAL_RSC)

    def group(self, counter, index, key, *, rsc=ROTATED_RSC):
        bits = (0x380 | (index << 4)) if self.legacy else 0x1380
        data = key if self.legacy else gtk_element(key, index)
        return self.frame(bits, counter, self.width if self.legacy else 0,
                          data=data, protect=True, rsc=rsc)

    def exchange(self):
        length = self.width if self.legacy else 0
        # AP B advertises different optional capabilities with the same
        # negotiated mode. Its WPA2 M3 also authenticates its own RSNXE.
        rsn = self.ie(ap=not self.roam)
        extension = ROAM_RSNXE if self.roam and not self.legacy else b""
        data = rsn if self.legacy else rsn + extension + gtk_element(self.initial, 1)
        result = {
            "ie": rsn, "gtk": self.initial, "newgtk": self.rotation, "ptk": self.derived,
            "m1": self.frame(0x88, 1, self.width, nonce=self.anonce),
            "m2": self.frame(0x108, 1, length, nonce=self.snonce, data=self.ie()),
            "m3": self.m3(data),
            "m4": self.frame(0x108 if self.legacy else 0x308, 2, length),
            "rekey": self.group(4, 2, self.rotation),
            "rekey_reply": self.frame(0x320 if self.legacy else 0x300, 4, length),
        }
        if self.legacy:
            result.update(group=self.group(3, 1, self.initial, rsc=INITIAL_RSC),
                          group_reply=self.frame(0x310, 3, length))
            if self.tkip and not self.roam:
                # Group Michael failure immediately after the initial GTK.
                result["michael"] = self.frame(0x0f00, 4, 0, version=1)
        return result

    def variations(self):
        beacon = self.ie(ap=True)
        mixed = self.ie(ap=True, transition=True)
        extension = element(244, bytes([0x21, 0]))
        key = gtk_element(self.initial, 1)
        variants = {
            "rsn_mismatch": self.m3(self.ie() + key),
            "duplicate_gtk": self.m3(beacon + key * 2),
            "missing_gtk": self.m3(beacon),
            "bad_padding": self.m3(beacon + key + b"\xdd\x01"),
            "unknown_ie": self.m3(beacon + key + element(1, bytes([0x82]))),
            "mixed_ap_rsn": mixed, "rsnxe": extension,
            "mixed_m3": self.m3(mixed + extension + key),
            "missing_rsnxe": self.m3(mixed + key),
            "bad_rsnxe": self.m3(mixed + element(244, bytes([1, 0])) + key),
            "different_gtk": self.m3(beacon + gtk_element(self.rotation, 1)),
            "duplicate_ie": self.m3(beacon * 2 + key),
            "duplicate_xe": self.m3(mixed + extension * 2 + key),
            "same_initial": self.group(4, 1, self.initial),
            "alias": self.group(4, 2, self.initial),
            "same_slot": self.group(4, 1, self.rotation),
            "retry": self.group(5, 2, self.rotation),
            "third": self.group(6, 1, sample("third", self.width)),
            "retired": self.group(7, 1, self.initial),
            "index_zero": self.group(4, 0, self.rotation),
        }
        for i in range(16):
            variants[f"rotation{i}"] = self.group(4 + i, i % 4, bytes([i + 1]) * self.width)
        return variants


class ProtectedSuite(Suite):
    def __init__(self, name, akm, *, direct=False, ap=AP, cached_sae=None):
        super().__init__(name, ap=ap, attempt=int(ap == ROAM_AP or cached_sae is not None))
        self.descriptor = {2: 2, 6: 3, 8: 0, 18: 0}[akm]
        self.akm = akm
        self.extension = element(244, b"\x20") if direct else b""
        self.sae = {}
        self.owe = {}
        if akm != 2:
            pmk = PMK
            if akm == 8:
                self.sae = cached_sae if cached_sae is not None else sae_exchange(name, direct, ap)
                pmk = self.sae["pmk"]
            elif akm == 18:
                self.owe = owe_exchange(name)
                pmk = self.owe["pmk"]
            context = b"".join(sorted([STA, ap]) + sorted([self.snonce, self.anonce]))
            self.derived = sha256_kdf(pmk, b"Pairwise key expansion", context, 48)

    def ie(self, *, ap=False):
        # The station uses the default BIP-CMAC-128. The AP spells it out.
        ie = super().ie()[:-3] + bytes([self.akm, 0xcc if ap else 0xc0, 0])
        return element(48, ie[2:] + (b"\0\0" + RSN + b"\x06" if ap else b""))

    def exchange(self):
        result = super().exchange()
        result.update(self.sae or self.owe)
        if self.owe:
            result["request"] = self.ie() + result.pop("request_dh")
            result["response"] = result["ie"] + result.pop("response_dh")
        if self.sae or self.owe:
            pmkid = element(221, RSN + b"\x04" + result["pmkid"])
            result["m1"] = self.frame(0x88, 1, self.width, nonce=self.anonce, data=pmkid)
        if self.sae:
            # With driver PMKSA caching the association request and M2 carry
            # one PMKID inside the RSNE. The H2E extension follows the RSNE.
            body = self.ie()[2:] + struct.pack("<H", 1) + self.sae["pmkid"]
            cached = element(48, body) + self.extension
            result["cached_station"] = cached
            result["cached_m2"] = self.frame(0x108, 1, 0, nonce=self.snonce, data=cached)
        station = self.ie() + self.extension
        result["station"] = station
        result["m2"] = self.frame(0x108, 1, 0, nonce=self.snonce, data=station)
        igtk = sample(self.name + "/igtk", 16)
        next_igtk = sample(self.name + "/newigtk", 16)
        ipn = bytes.fromhex("563412000000")
        rotated = bytes.fromhex("654321000000")

        def management(key, slot=4, counter=ipn):
            return element(221, RSN + b"\x09" + struct.pack("<H", slot) + counter + key)

        def rekey(counter, data):
            return self.frame(0x1380, counter, 0, data=data, protect=True, rsc=ROTATED_RSC)

        base = result["ie"] + self.extension + gtk_element(self.initial, 1)
        new = gtk_element(self.rotation, 2)
        initial = management(igtk)
        change = management(next_igtk, 5, rotated)
        result.update(igtk=igtk, newigtk=next_igtk, ipn=ipn, newipn=rotated,
                      m3=self.m3(base + initial), rekey=rekey(4, new + change),
                      changed_igtk=self.m3(base + change),
                      missing=self.m3(base), duplicate=self.m3(base + initial * 2),
                      short=self.m3(base + management(igtk[:-1])),
                      long=self.m3(base + management(igtk + b"x")),
                      bad_slot=self.m3(base + management(igtk, 3)),
                      bad_mgmt=self.m3(base + initial + element(221, RSN + b"\x0b")),
                      missing_rekey=rekey(4, new),
                      only_gtk=rekey(4, new + management(igtk, 4, rotated)),
                      only_igtk=rekey(4, gtk_element(self.initial, 1) + change),
                      retired=rekey(5, gtk_element(self.initial, 1) + initial),
                      retired_reply=self.frame(0x300, 5, 0))
        if self.roam:
            fields = ("ie", "gtk", "newgtk", "igtk", "newigtk", "ipn", "newipn", "ptk",
                      "m1", "m2", "m3", "m4", "rekey", "rekey_reply")
            if self.owe:
                fields += ("private", "pmk", "pmkid", "request", "response", "station")
            if self.sae:
                fields += ("sta_rand", "sta_mask", "ap_rand", "ap_mask", "pmk", "pmkid",
                           "cached_station", "cached_m2")
            return {field: result[field] for field in fields}
        if self.name == "pmf":
            for i in range(16):
                # Keep the GTK fixed until the IGTK history is full.
                data = new if i == 15 else gtk_element(self.initial, 1)
                data += management(bytes([i + 1]) * 16, 4 + i % 2, rotated)
                result[f"rotation{i}"] = rekey(4 + i, data)
        if self.extension:
            result["missing_xe"] = self.m3(result["ie"] + gtk_element(self.initial, 1) + initial)
        return result


def generate():
    password_key = hashlib.pbkdf2_hmac("sha1", b"password", b"IEEE", 4096, 32)
    cases = {"pmk": PMK, "snonce": SNONCE, "initial_rsc": INITIAL_RSC, "rotated_rsc": ROTATED_RSC,
             "roam_ap": ROAM_AP, "roam_rsnxe": ROAM_RSNXE}

    def add(suite):
        values = suite.exchange()
        if suite.name == "ccmp":
            values.update(suite.variations())
        cases.update({f"{suite.name}_{key}": value for key, value in values.items()})

    for name, options in [
        ("ccmp", {}),
        ("wpa_ccmp", {"legacy": True}),
        ("rsn_tkip", {"tkip": True}),
        ("wpa_tkip", {"legacy": True, "tkip": True}),
        ("derived", {"pmk": password_key}),
    ]:
        add(Suite(name, **options))
        add(Suite(name + "_roam", ap=ROAM_AP, attempt=1, **options))
    # Return to AP A with its original ANonce but a fresh station nonce.
    add(Suite("derived_return", pmk=password_key, attempt=2))
    for name, akm, direct in [("pmf", 2, False), ("psk256", 6, False),
                              ("sae", 8, False), ("h2e", 8, True), ("owe", 18, False)]:
        first = ProtectedSuite(name, akm, direct=direct)
        add(first)
        add(ProtectedSuite(name + "_roam", akm, direct=direct, ap=ROAM_AP))
        if first.sae:
            # Reuse the SAE result and AP nonce. Only the station supplies a fresh
            # nonce for the new PTK. The AP also rotates its group keys.
            reconnect = ProtectedSuite(name + "_reconnect", akm, direct=direct, cached_sae=first.sae)
            values = reconnect.exchange()
            for key in ("cached_m2", "m3", "m4", "ptk", "gtk", "igtk", "ipn"):
                cases[f"{reconnect.name}_{key}"] = values[key]
    return "".join(f"{key} {val.hex()}\n" for key, val in sorted(cases.items()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    content = generate()
    if args.write:
        OUTPUT.write_text(content)
    if OUTPUT.read_text() != content:
        raise ValueError("tests/vectors.txt is stale")
    print(f"{len(content.splitlines())} synthetic vectors verified")
