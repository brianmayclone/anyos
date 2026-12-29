"""Compares recordings with their text by speech recognition. Results are kept
beside the recordings, so everything is listened to once."""

import concurrent.futures
import difflib
import json
import re
import subprocess
import unicodedata

import make
import service


def plain(text):
    text = unicodedata.normalize("NFKD", text.lower().replace("ß", "ss").replace("œ", "oe"))
    text = "".join(c for c in text if not unicodedata.combining(c))
    return re.findall(r"[a-z0-9]+", text)


def seconds(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path], capture_output=True, text=True)
    return float(out.stdout)


def heard(path, language):
    note = path.with_suffix(".json")
    if not note.exists():
        got = json.loads(service.call("/v1/speech-to-text", form={"model_id": "scribe_v3", "file": f"@{path}", "tag_audio_events": "false"}))
        note.write_text(json.dumps({"language": got["language_code"], "text": got["text"]}, ensure_ascii=False))
    return json.loads(note.read_text())


def check(languages, options):
    jobs = []
    for language in languages:
        for (who, text, where), (_, english, _) in zip(make.spoken(language), make.lines()):
            path, _ = make.recording(who, text, language)
            if path.exists() and re.search(options.get("only", ""), f"{who} {where} {english}"):
                jobs.append((path, language, who, text))

    def one(job):
        path, language, who, text = job
        got = heard(path, language)
        same = difflib.SequenceMatcher(None, " ".join(plain(text)), " ".join(plain(got["text"])), autojunk=False).ratio()
        return same, seconds(path), got, job

    with concurrent.futures.ThreadPoolExecutor(5) as pool:
        all_ = sorted(pool.map(one, jobs), key=lambda r: r[0])
    bad = 0
    for same, long, got, (path, language, who, text) in all_:
        pace = len(text) / long
        if same < float(options.get("least", 0.93)) or not 7 < pace < 24 or got["language"][:2] != language[:2]:
            bad += 1
            print(f"{make.key(who, text)} {language} {who} same={same:.2f} {long:.1f}s {pace:.0f}/s {got['language']}\n  is:    {text}\n  heard: {got['text']}")
    print(f"{len(all_)} heard, {bad} to look at, {sum(r[1] for r in all_) / 60:.1f} minutes, {service.spent()[0]} credits used")
