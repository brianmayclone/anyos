#!/usr/bin/env python3
"""Has the spoken lines of Forger read aloud and packs them for the game.

  make.py list [en|de|fr|it]     every line with its speaker
  make.py cast                   keep the chosen voices in the account
  make.py read LANGUAGE.. [--only=WORD] [--limit=N]   record what is missing
  make.py pack                   build/stimmen/voices for the game
  make.py check [LANGUAGE..]     listen to the recordings by speech recognition

A recording is named after everything that makes it what it is, so nothing is
paid for twice and an interrupted run goes on where it stopped.
"""
import concurrent.futures
import hashlib
import json
import pathlib
import re
import subprocess
import sys

import service

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
OUT = ROOT / "build" / "stimmen"
CACHE = OUT / "cache"
STORY = ROOT / "libs" / "libforger" / "src" / "story"
LANGUAGES = ["en", "de", "fr", "it"]
PEOPLE = "Mara|Jorin|Kasper|Runa|Levin"
VILLAGERS = ["Woman", "Man", "OldWoman", "OldMan"]
TEXT = r'"((?:[^"\\]|\\.)*)"'
# Never more than this of the monthly credits, as the user has said.
MOST = 300_000


def words(literal):
    return json.loads('"' + literal + '"')


def lines():
    """Every spoken line: speaker, English words, where they belong."""
    out = []
    for text in re.findall(r"^    " + TEXT + ",$", (STORY / "prologue.rs").read_text(), re.M):
        out.append(("Narrator", words(text), "prologue"))
    tale = (ROOT / "apps/forger/src/ui/tale.rs").read_text()
    out.append(("Narrator", words(re.search(r"const LETTER: &str = " + TEXT, tale)[1]), "letter"))
    for name in ["tasks", "errands", "dash", "voyage", "post"]:
        source = (STORY / (name + ".rs")).read_text()
        for part in re.split(r"(?=\b(?:main|side)\()", source):
            chapter = re.match(r"(?:main|side)\(\s*\w+,\s*(\d+)", part)
            for who, text in re.findall(r"\.by\(\s*(\w+),\s*" + TEXT, part):
                out.append((who, words(text), f"{name} {chapter[1] if chapter else '?'}"))
    for task, who, text in re.findall(rf"^    hint\((\d+), \w+, ({PEOPLE}), [\w:]+, " + TEXT, (STORY / "advice.rs").read_text(), re.M):
        out.append((who, words(text), f"hint {task}"))
    for who, text in re.findall(rf"({PEOPLE}) => " + TEXT, (STORY / "bonds.rs").read_text()):
        out.append((who, words(text), "bonds"))
    for text in re.findall(TEXT, re.search(r"const LOCALS.*?\];", tale, re.S)[0]):
        out += [(who, words(text), "platform") for who in VILLAGERS]
    ending = (STORY / "epilogue.rs").read_text().split("fn land", 1)[1]
    for text in re.findall(TEXT, ending):
        if len(text) > 20:
            out.append(("Narrator", words(text), "ending"))
    book = (ROOT / "apps/forger/src/tome.rs").read_text()
    out.append(("Storyteller", words(re.search(r"const TITLE: &str = " + TEXT, book)[1]), "lake"))
    for text in re.findall("^    " + TEXT + ",$", book, re.M):
        out.append(("Storyteller", words(text), "lake"))
    rest = (ROOT / "apps/forger/src/reader.rs").read_text()
    out.append(("Far", words(re.search(r"const REST: &str = " + TEXT, rest)[1]), "lake"))
    return list(dict.fromkeys(out))


def translations(language):
    if language == "en":
        return None
    return json.loads((ROOT / f"sysroot/System/translations/{language}.json").read_text())


def spoken(language):
    """Speaker, words on the picture, and where they belong."""
    table = translations(language)
    return [(who, text if table is None else table.get(text, text), where) for who, text, where in lines()]


CAST = json.loads((HERE / "cast.json").read_text())
SPEECH = json.loads((HERE / "speech.json").read_text())


def request(who, text, language):
    """What the service is asked for."""
    for name, sound in SPEECH["names"].get(language, {}).items():
        text = re.sub(rf"\b{name}\b", sound, text)
    how = SPEECH["ways"].get(who, "")
    if "request" in CAST[who]:
        return {"text": how + text, "language_code": language} | CAST[who]["request"]
    return {
        "text": how + text,
        "model_id": SPEECH["model"],
        "language_code": language,
        "voice_settings": {"stability": CAST[who].get("stability", 0.5), "similarity_boost": 0.8, "use_speaker_boost": True},
        "seed": SPEECH["again"].get(key(who, text), 1),
    }


def key(who, text):
    """The name of a line in the game: FNV-1a of speaker and words."""
    h = 0xCBF29CE484222325
    for b in (who + "\n" + text).encode():
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{h:016x}"


def recording(who, text, language):
    ask = request(who, text, language)
    if CAST[who].get("finished"):
        # Mixed by hand, it stays exactly like this.
        return CACHE / language / (key(who, text) + ".mp3"), ask
    name = hashlib.sha256(json.dumps([CAST[who].get("voice"), ask], sort_keys=True).encode()).hexdigest()[:24]
    return CACHE / language / (name + ".mp3"), ask


def cost(ask):
    return len(ask["text"]) * (0.5 if "turbo" in ask["model_id"] else 1.0)


def read(languages, only="", limit=None):
    todo = {}
    for language in languages:
        for (who, text, where), (_, english, _) in zip(spoken(language), lines()):
            path, ask = recording(who, text, language)
            if not path.exists() and not CAST[who].get("finished") and (not only or re.search(only, f"{who} {where} {english}")):
                todo[path] = (who, ask)
    todo = dict(list(todo.items())[:limit])
    used, _ = service.spent()
    price = sum(cost(ask) for _, ask in todo.values())
    print(f"{len(todo)} lines for about {price:.0f} credits, {used} used so far")
    if used + price > MOST:
        sys.exit("That is more than allowed.")

    def one(item):
        path, (who, ask) = item
        data = service.call(f"/v1/text-to-speech/{CAST[who]['voice']}?output_format=mp3_44100_128", ask)
        path.parent.mkdir(parents=True, exist_ok=True)
        part = path.with_suffix(".part")
        part.write_bytes(data)
        part.rename(path)

    failed = 0
    with concurrent.futures.ThreadPoolExecutor(5) as pool:
        for work in concurrent.futures.as_completed([pool.submit(one, i) for i in todo.items()]):
            if work.exception():
                failed += 1
                print("failed:", work.exception())
    print(f"done, {failed} failed, {service.spent()[0]} credits used")
    return failed


# Silence away at both ends, one loudness for all, a breath of quiet at the end.
TIDY = ("silenceremove=start_periods=1:start_threshold=-48dB:start_silence=0.04,areverse,"
        "silenceremove=start_periods=1:start_threshold=-48dB:start_silence=0.12,areverse,"
        "highpass=f=60,loudnorm=I=-18:TP=-2:LRA=9,afade=t=in:d=0.01")


def tidy(source, target, *codec, way=TIDY):
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", source, "-af", way, "-ac", "1", "-ar", "48000", "-map_metadata", "-1", "-fflags", "+bitexact", *codec, target], check=True)


def pack():
    target = OUT / "voices"
    whole = 0
    for language in LANGUAGES:
        folder = target / language
        folder.mkdir(parents=True, exist_ok=True)
        jobs, wanted = [], set()
        for who, text, _ in spoken(language):
            source, _ = recording(who, text, language)
            name = key(who, text) + ".ogg"
            if source.exists() and key(who, text) not in SPEECH["silent"]:
                wanted.add(name)
                file = folder / name
                if not file.exists() or file.stat().st_mtime < source.stat().st_mtime:
                    jobs.append((source, file, "anull" if CAST[who].get("finished") else TIDY))
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            list(pool.map(lambda j: tidy(*j[:2], "-c:a", "libvorbis", "-q:a", "4" if j[2] != TIDY else "2", way=j[2]), jobs))
        for old in folder.iterdir():
            if old.name not in wanted:
                old.unlink()
        size = sum(f.stat().st_size for f in folder.iterdir())
        whole += size
        print(f"{language}: {len(wanted)} of {len(set((w, t) for w, t, _ in spoken(language)))} lines, {size / 1e6:.1f} MB")
    (target / "LICENSE.txt").write_text((HERE / "LICENSE-voices.txt").read_text())
    files = sorted(f for f in target.rglob("*") if f.is_file() and f.name != "SHA256SUMS")
    (target / "SHA256SUMS").write_text("".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.relative_to(target)}\n" for f in files))
    print(f"together {whole / 1e6:.1f} MB")


def cast():
    """Keep the chosen drafts in the account and write down their numbers."""
    for name, person in CAST.items():
        if "voice" not in person and "draft" in person:
            made = service.ask("/v1/text-to-voice", {"voice_name": "Forger " + name, "voice_description": person["design"], "generated_voice_id": person["draft"]})
            person["voice"] = made["voice_id"]
            (HERE / "cast.json").write_text(json.dumps(CAST, indent=2, ensure_ascii=False) + "\n")
            print(name, "kept")


if __name__ == "__main__":
    order, *rest = sys.argv[1:] or ["help"]
    names = [a for a in rest if not a.startswith("--")] or LANGUAGES
    options = dict(a[2:].split("=", 1) for a in rest if a.startswith("--"))
    if order == "list":
        for language in names[:1]:
            for who, text, where in spoken(language):
                print(f"{key(who, text)} [{where}] {who}: {text}")
    elif order == "read":
        sys.exit(read(names, options.get("only", ""), int(options["limit"]) if "limit" in options else None) > 0)
    elif order == "pack":
        pack()
    elif order == "cast":
        cast()
    elif order == "check":
        import listen
        listen.check(names, options)
    else:
        print(__doc__)
