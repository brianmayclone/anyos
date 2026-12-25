#!/usr/bin/env python3
"""MuseScore opens a scale, plays it and quits. The sound card records what is heard.
Takes the options of mxe_app.py; --app is "MuseScore 4.app", which is not part of the
repository."""
import array
import cmath
import os
from pathlib import Path
import subprocess
import sys
import tempfile

NOTES = [(s, 4) for s in "CDEFGAB"] + [("C", 5)]
STEPS = r"""
wait 60
click 725 590
wait 2
click 725 590
wait 2
click 725 590
wait 4
click 96 70
wait 5
shot score
click 622 70
wait 7
shot played
key ctrl-q
wait 5
shot question
click 420 451
wait 5
shot quit
"""


def score():
    def note(step, octave):
        return f"<note><pitch><step>{step}</step><octave>{octave}</octave></pitch><duration>1</duration><type>quarter</type></note>"
    start = ("<attributes><divisions>1</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time>"
             "<clef><sign>G</sign><line>2</line></clef></attributes>")
    bars = "".join(f'<measure number="{n + 1}">{start * (not n)}{"".join(note(*x) for x in NOTES[n * 4:n * 4 + 4])}</measure>' for n in range(2))
    return ('<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 3.1 Partwise//EN" '
            '"http://www.musicxml.org/dtds/partwise.dtd"><score-partwise version="3.1"><work><work-title>Tonleiter</work-title></work><part-list>'
            f'<score-part id="P1"><part-name>Piano</part-name></score-part></part-list><part id="P1">{bars}</part></score-partwise>')


def heard(path):
    """The notes follow each other in half a second each, at 120 beats per minute."""
    data = path.read_bytes()[44:]
    pcm = array.array("h", data[:len(data) & ~3])[::2]
    start = next((i for i, v in enumerate(pcm) if abs(v) > 300), None)
    if start is None:
        raise SystemExit("no sound")
    right = [261.63, 293.66, 329.63, 349.23, 392.00, 440.00, 493.88, 523.25]
    for n in range(8):
        part = pcm[start + n * 24000 + 4800:start + n * 24000 + 19200]
        strength = [abs(sum(v * cmath.exp(-2j * cmath.pi * f * i / 48000) for i, v in enumerate(part))) for f in right]
        if len(part) < 14400 or strength.index(max(strength)) != n:
            raise SystemExit(f"note {n + 1} is wrong: {[round(s) for s in strength]}")
    print("PASS a scale of eight notes", flush=True)


with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    (folder / "scale.musicxml").write_text(score())
    (folder / "steps").write_text(STEPS)
    sound = folder / "sound.wav"
    status = subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--audio-capture", sound,
                             "--file", f"{folder / 'scale.musicxml'}=/Users/Shared/scale.musicxml",
                             "--run", 'cp /Users/Shared/scale.musicxml $HOME/scale.musicxml && mxe run "/Applications/MuseScore 4.app/Contents/MacOS/mscore" /Users/brian/scale.musicxml',
                             folder / "steps"], env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/MuseScore"}).returncode
    if not status:
        heard(sound)
    raise SystemExit(status)
