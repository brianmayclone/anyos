#!/usr/bin/env python3
"""Build anySonar's place data for traceroute (resources/hints.bin, geo_city.bin).

Usage:
  gen_city.py hints out.bin airports.csv regions.csv
  gen_city.py dbip  out.bin dbip-city-lite-YYYY-MM.csv[.gz]

hints  Location hints in router host names. Sources: OurAirports
       (https://ourairports.com/data/, public domain) for IATA codes and
       city names of airports with scheduled service, plus a short curated
       list of carrier abbreviations (Telia "ffm", NTT "frnkge", Deutsche
       Telekom "F.DE.NET.DTAG.DE", ...). The app only accepts a hint whose
       country matches the address and whose distance fits the measured RTT.

dbip   DB-IP "IP to City Lite", CC BY 4.0 (https://db-ip.com). City
       districts in parentheses are dropped, IPv6 is folded to /40 prefixes.
       Used only after the user agreed and switched it on.

hints.bin (little endian): magic "HNT1", n:u32, then n records sorted by key:
  kind:u8 (0 IATA, 1 city name, 2 carrier alias, 3 Telekom city code),
  klen:u8, key (lowercase a-z), cc:2, lat:i32, lon:i32 (1e-4 degrees),
  city: u8 len + UTF-8, region: u8 len + UTF-8

geo_city.bin (little endian), read with seeks, never loaded whole:
  magic "CIT1", date: 10 bytes ASCII, pad:u16,
  nreg, nplace, n4, n6: u32,
  off_reg, off_place, off_idx4, off_lo4, off_pl4, off_idx6, off_k6, off_pl6, off_str: u32
  regions: nreg * (cc:2, pad:2, name:u32 string offset)
  places:  nplace * (region:u32, name:u32, lat:i32, lon:i32)
  idx4: 65537 * u32  first IPv4 entry whose top 16 bits are >= the bucket
  lo4:  n4 * u16     low 16 bits of each IPv4 range start (sorted)
  pl4:  n4 * u32     place index, 0xFFFFFFFF = none
  idx6: 65537 * u32  same for the top 16 bits of the upper 64 IPv6 bits
  k6:   n6 * u64     upper 64 bits of each IPv6 range start (sorted)
  pl6:  n6 * u32
  strings: u8 len + UTF-8, offsets relative to off_str
A lookup takes the last start <= address, so a range ends where the next one
starts; a bucket without a match falls back to the entry before the bucket.
"""
import csv, gzip, ipaddress, re, struct, sys, unicodedata

NONE = 0xFFFFFFFF

# German names for regions and cities of DE, AT and CH (sources name them in English).
REGION_DE = {
    ("DE", "Hesse"): "Hessen", ("DE", "Bavaria"): "Bayern", ("DE", "North Rhine-Westphalia"): "Nordrhein-Westfalen",
    ("DE", "Lower Saxony"): "Niedersachsen", ("DE", "Baden-Wurttemberg"): "Baden-Württemberg",
    ("DE", "Baden-Württemberg"): "Baden-Württemberg", ("DE", "State of Berlin"): "Berlin", ("DE", "Berlin"): "Berlin",
    ("DE", "Saxony"): "Sachsen", ("DE", "Rheinland-Pfalz"): "Rheinland-Pfalz", ("DE", "Rhineland-Palatinate"): "Rheinland-Pfalz",
    ("DE", "Brandenburg"): "Brandenburg", ("DE", "Schleswig-Holstein"): "Schleswig-Holstein", ("DE", "Thuringia"): "Thüringen",
    ("DE", "Saxony-Anhalt"): "Sachsen-Anhalt", ("DE", "Hamburg"): "Hamburg", ("DE", "Free and Hanseatic City of Hamburg"): "Hamburg",
    ("DE", "Mecklenburg-Vorpommern"): "Mecklenburg-Vorpommern", ("DE", "Mecklenburg-Western Pomerania"): "Mecklenburg-Vorpommern",
    ("DE", "Saarland"): "Saarland", ("DE", "Bremen"): "Bremen", ("DE", "City state Bremen"): "Bremen",
    ("DE", "Free Hanseatic City of Bremen"): "Bremen",
    ("AT", "Vienna"): "Wien", ("AT", "State of Vienna"): "Wien", ("AT", "Lower Austria"): "Niederösterreich",
    ("AT", "Upper Austria"): "Oberösterreich", ("AT", "Styria"): "Steiermark", ("AT", "Tyrol"): "Tirol",
    ("AT", "Salzburg"): "Salzburg", ("AT", "State of Salzburg"): "Salzburg", ("AT", "Carinthia"): "Kärnten",
    ("AT", "Vorarlberg"): "Vorarlberg", ("AT", "Burgenland"): "Burgenland",
    ("CH", "Zurich"): "Zürich", ("CH", "Zürich"): "Zürich", ("CH", "Fribourg"): "Freiburg", ("CH", "Bern"): "Bern",
    ("CH", "Vaud"): "Waadt", ("CH", "Basel-City"): "Basel-Stadt", ("CH", "Aargau"): "Aargau", ("CH", "Geneva"): "Genf",
    ("CH", "Saint Gall"): "St. Gallen", ("CH", "St. Gallen"): "St. Gallen", ("CH", "Lucerne"): "Luzern",
    ("CH", "Ticino"): "Tessin", ("CH", "Valais"): "Wallis", ("CH", "Grisons"): "Graubünden",
    ("CH", "Basel-Landschaft"): "Basel-Landschaft", ("CH", "Solothurn"): "Solothurn", ("CH", "Zug"): "Zug",
    ("CH", "Thurgau"): "Thurgau", ("CH", "Schwyz"): "Schwyz", ("CH", "Neuchâtel"): "Neuenburg", ("CH", "Jura"): "Jura",
    ("CH", "Schaffhausen"): "Schaffhausen", ("CH", "Obwalden"): "Obwalden", ("CH", "Glarus"): "Glarus",
    ("CH", "Appenzell Ausserrhoden"): "Appenzell Ausserrhoden", ("CH", "Nidwalden"): "Nidwalden", ("CH", "Uri"): "Uri",
    ("CH", "Appenzell Innerrhoden"): "Appenzell Innerrhoden",
}
CITY_DE = {
    "Munich": "München", "Cologne": "Köln", "Nuremberg": "Nürnberg", "Hanover": "Hannover", "Brunswick": "Braunschweig",
    "Vienna": "Wien", "Zurich": "Zürich", "Geneva": "Genf", "Lucerne": "Luzern", "Basel": "Basel", "Berne": "Bern",
}
# Carrier abbreviations -> IATA code of the city's airport (position source).
# IATA city codes (several airports), written as airport codes by carriers
# (Cogent "par01", "lon01"). Kind 0 like airports: need the country or a
# site number.
METRO = {
    "par": "CDG", "lon": "LHR", "nyc": "JFK", "was": "IAD", "chi": "ORD", "tyo": "NRT", "rom": "FCO", "mil": "MXP",
    "sto": "ARN", "osa": "KIX", "sel": "ICN", "bjs": "PEK", "sao": "GRU", "rio": "GIG", "yto": "YYZ", "ymq": "YUL",
    "bue": "EZE", "mow": "SVO", "dtt": "DTW", "qdf": "DFW", "qhou": "IAH", "ber": "BER", "osl": "OSL", "rek": "KEF",
    "jkt": "CGK", "bkk": "BKK", "lax": "LAX", "sfo": "SFO", "sea": "SEA", "mia": "MIA",
}

ALIASES = {
    "ffm": "FRA", "frnkge": "FRA", "amstnl": "AMS", "londen": "LHR", "ldn": "LHR", "prs": "CDG", "parsfr": "CDG",
    "mlanit": "LIN", "mil": "LIN", "mdrdsp": "MAD", "hbg": "HAM", "sto": "ARN", "kbn": "CPH", "zch": "ZRH",
    "war": "WAW", "nyk": "JFK", "nycmny": "JFK", "asbnva": "IAD", "ash": "IAD", "chcgil": "ORD", "chi": "ORD",
    "dllstx": "DFW", "dls": "DFW", "snjsca": "SJC", "lsanca": "LAX", "sttlwa": "SEA",
}
# Deutsche Telekom names routers "<x>.<CODE>.DE.NET.DTAG.DE" with vehicle plate city codes.
DTAG = {
    "b": ("Berlin", "Berlin", 52.5200, 13.4050), "f": ("Frankfurt am Main", "Hessen", 50.1109, 8.6821),
    "hh": ("Hamburg", "Hamburg", 53.5511, 9.9937), "m": ("München", "Bayern", 48.1374, 11.5755),
    "k": ("Köln", "Nordrhein-Westfalen", 50.9375, 6.9603), "d": ("Düsseldorf", "Nordrhein-Westfalen", 51.2277, 6.7735),
    "s": ("Stuttgart", "Baden-Württemberg", 48.7758, 9.1829), "h": ("Hannover", "Niedersachsen", 52.3759, 9.7320),
    "l": ("Leipzig", "Sachsen", 51.3397, 12.3731), "n": ("Nürnberg", "Bayern", 49.4521, 11.0767),
    "do": ("Dortmund", "Nordrhein-Westfalen", 51.5136, 7.4653), "e": ("Essen", "Nordrhein-Westfalen", 51.4556, 7.0116),
    "hb": ("Bremen", "Bremen", 53.0793, 8.8017), "dd": ("Dresden", "Sachsen", 51.0504, 13.7373),
    "ka": ("Karlsruhe", "Baden-Württemberg", 49.0069, 8.4037), "ma": ("Mannheim", "Baden-Württemberg", 49.4875, 8.4660),
}
# First words of place names that say nothing on their own.
WEAK = {"santa", "saint", "sankt", "north", "south", "east", "west", "puerto", "porto", "nueva", "nuevo", "great",
        "grand", "little", "upper", "lower", "fort", "mount", "point", "isla", "ilha", "cape", "lake", "sierra",
        "villa", "ciudad", "costa", "monte", "bahia", "punta", "santo", "sainte", "royal", "union", "pointe",
        # Generic words that also appear in router and company host names.
        "international", "national", "regional", "central", "general", "global", "metro", "valley", "springs",
        "beach", "island", "harbor", "harbour", "station", "airport", "junction", "center", "centre", "network",
        "telecom", "cable", "data", "cloud", "hosting", "server", "gateway", "border", "transit", "access"}


def ascii_key(s):
    s = s.replace("ä", "ae").replace("ö", "oe").replace("ü", "ue").replace("ß", "ss")
    s = unicodedata.normalize("NFKD", s).encode("ascii", "ignore").decode().lower()
    return re.sub(r"[^a-z]", "", s)


def plain_key(s):
    s = unicodedata.normalize("NFKD", s).encode("ascii", "ignore").decode().lower()
    return re.sub(r"[^a-z]", "", s)


def city_clean(name):
    name = re.sub(r"\s*\(.*$", "", name).strip()  # districts, even unclosed ones
    name = name.split(" / ")[0].strip()
    return CITY_DE.get(name, name)


def region_name(cc, name):
    return REGION_DE.get((cc, name), name)


def put_str(b):
    b = b.encode("utf-8")[:255]
    return struct.pack("<B", len(b)) + b


def hints(out, airports_csv, regions_csv):
    regions = {}
    with open(regions_csv, encoding="utf-8") as f:
        for r in csv.DictReader(f):
            regions[r["code"]] = r["name"]
    ports = {}
    rank = {"large_airport": 0, "medium_airport": 1}
    with open(airports_csv, encoding="utf-8") as f:
        for r in csv.DictReader(f):
            iata = r["iata_code"].strip().upper()
            if r["type"] not in rank or r["scheduled_service"] != "yes" or not re.fullmatch(r"[A-Z]{3}", iata):
                continue
            cc = r["iso_country"]
            city = city_clean(r["municipality"] or r["name"])
            reg = region_name(cc, regions.get(r["iso_region"], ""))
            rec = (rank[r["type"]], cc, float(r["latitude_deg"]), float(r["longitude_deg"]), city, reg)
            if iata not in ports or rec[0] < ports[iata][0]:
                ports[iata] = rec
    recs = []
    for iata, (_, cc, lat, lon, city, reg) in ports.items():
        recs.append((iata.lower(), 0, cc, lat, lon, city, reg))
        keys = {ascii_key(city), plain_key(city)}
        first = city.split()[0] if city.split() else ""
        if len(first) >= 5 and plain_key(first) not in WEAK:
            keys |= {ascii_key(first), plain_key(first)}
        for k in keys:
            if len(k) >= 5:
                recs.append((k, 1, cc, lat, lon, city, reg))
    for code, iata in METRO.items():
        if len(code) == 3 and iata in ports and code.upper() not in ports:
            _, cc, lat, lon, city, reg = ports[iata]
            recs.append((code, 0, cc, lat, lon, city, reg))
    for alias, iata in ALIASES.items():
        _, cc, lat, lon, city, reg = ports[iata]
        recs.append((alias, 2, cc, lat, lon, city, reg))
    for code, (city, reg, lat, lon) in DTAG.items():
        recs.append(("dtag" + code, 3, "DE", lat, lon, city, reg))
    seen, uniq = set(), []
    for r in sorted(recs, key=lambda r: (r[0], r[1], r[2], r[5])):
        k = (r[0], r[1], r[2], r[5])
        if k not in seen:
            seen.add(k)
            uniq.append(r)
    data = bytearray(b"HNT1" + struct.pack("<I", len(uniq)))
    for key, kind, cc, lat, lon, city, reg in uniq:
        kb = key.encode()
        data += struct.pack("<BB", kind, len(kb)) + kb + cc.encode()[:2].ljust(2, b"?")
        data += struct.pack("<ii", round(lat * 1e4), round(lon * 1e4)) + put_str(city) + put_str(reg)
    open(out, "wb").write(data)
    print(f"{out}: {len(uniq)} hints ({len(ports)} airports), {len(data)} bytes")


def dbip(out, path):
    date = re.search(r"(\d{4}-\d{2})", path)
    date = (date.group(1) + "-01") if date else "0000-00-00"
    strings = bytearray()
    str_off = {}

    def s(text):
        if text not in str_off:
            str_off[text] = len(strings)
            strings.extend(put_str(text))
        return str_off[text]

    regions, places = {}, {}
    sums = {}
    v4, v6 = [], []
    opener = gzip.open if path.endswith(".gz") else open
    with opener(path, "rt", encoding="utf-8") as f:
        for r in csv.reader(f):
            start, _end, _cont, cc, reg, city, lat, lon = r
            a = ipaddress.ip_address(start)
            if cc in ("", "ZZ", "XX") or len(cc) != 2:
                p = NONE
            else:
                reg = region_name(cc, reg)
                city = city_clean(city)
                rk = (cc, reg)
                if rk not in regions:
                    regions[rk] = len(regions)
                pk = (regions[rk], city)
                if pk not in places:
                    places[pk] = len(places)
                    sums[pk] = [0.0, 0.0, 0]
                p = places[pk]
                acc = sums[pk]
                acc[0] += float(lat); acc[1] += float(lon); acc[2] += 1
            if a.version == 4:
                v4.append((int(a), p))
            else:
                v6.append(((int(a) >> 64) >> 24 << 24, p))  # fold to /40

    def merge(lst):
        lst.sort(key=lambda e: e[0])
        out = []
        for k, p in lst:
            if out and out[-1][0] == k:
                continue  # first range in a folded prefix wins
            if out and out[-1][1] == p:
                continue
            out.append((k, p))
        return out

    v4, v6 = merge(v4), merge(v6)

    def index(keys, shift):
        idx, i = [], 0
        for b in range(65537):
            while i < len(keys) and (keys[i] >> shift) < b:
                i += 1
            idx.append(i)
        return idx

    reg_bin = bytearray()
    for (cc, name), _ in sorted(regions.items(), key=lambda e: e[1]):
        reg_bin += cc.encode()[:2] + b"\0\0" + struct.pack("<I", s(name))
    place_bin = bytearray()
    for (ri, city), pi in sorted(places.items(), key=lambda e: e[1]):
        la, lo, n = sums[(ri, city)]
        place_bin += struct.pack("<IIii", ri, s(city), round(la / n * 1e4), round(lo / n * 1e4))
    k4 = [k for k, _ in v4]
    k6 = [k for k, _ in v6]
    idx4 = struct.pack("<65537I", *index(k4, 16))
    lo4 = struct.pack(f"<{len(v4)}H", *[k & 0xFFFF for k in k4])
    pl4 = struct.pack(f"<{len(v4)}I", *[p for _, p in v4])
    idx6 = struct.pack("<65537I", *index(k6, 48))
    k6b = struct.pack(f"<{len(v6)}Q", *k6)
    pl6 = struct.pack(f"<{len(v6)}I", *[p for _, p in v6])
    head_len = 4 + 10 + 2 + 4 * 4 + 9 * 4
    parts = [reg_bin, place_bin, idx4, lo4, pl4, idx6, k6b, pl6, strings]
    offs, o = [], head_len
    for p in parts:
        offs.append(o)
        o += len(p)
    head = b"CIT1" + date.encode()[:10].ljust(10, b"0") + b"\0\0"
    head += struct.pack("<4I", len(regions), len(places), len(v4), len(v6)) + struct.pack("<9I", *offs)
    with open(out, "wb") as f:
        f.write(head)
        for p in parts:
            f.write(p)
    print(f"{out}: {len(regions)} regions, {len(places)} places, {len(v4)} IPv4 + {len(v6)} IPv6 ranges, {o} bytes")


if __name__ == "__main__":
    if len(sys.argv) >= 5 and sys.argv[1] == "hints":
        hints(sys.argv[2], sys.argv[3], sys.argv[4])
    elif len(sys.argv) >= 4 and sys.argv[1] == "dbip":
        dbip(sys.argv[2], sys.argv[3])
    else:
        sys.exit(__doc__)
