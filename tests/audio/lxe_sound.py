#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Host test of lxe-sound with the PulseAudio client library of this computer.

The server is the one of the image. Only its devices are replaced, so the
packets, the conversion and the timing are tested without a sound card.
"""
import array, ctypes as C, math, os, pathlib, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parents[2]
U8, S16, F32, S24 = 0, 3, 5, 9
PLAYBACK, RECORD = 1, 2


class Spec(C.Structure):
    _fields_ = [("format", C.c_int), ("rate", C.c_uint32), ("channels", C.c_uint8)]


class Buffer(C.Structure):
    _fields_ = [(n, C.c_uint32) for n in ("maxlength", "tlength", "prebuf", "minreq", "fragsize")]


def library():
    try:
        simple, pulse = C.CDLL("libpulse-simple.so.0"), C.CDLL("libpulse.so.0")
    except OSError:
        return None
    simple.pa_simple_new.restype = C.c_void_p
    simple.pa_simple_new.argtypes = [C.c_char_p, C.c_char_p, C.c_int, C.c_char_p, C.c_char_p,
                                     C.POINTER(Spec), C.c_void_p, C.POINTER(Buffer), C.POINTER(C.c_int)]
    for name in ("write", "read"):
        getattr(simple, "pa_simple_" + name).argtypes = [C.c_void_p, C.c_char_p, C.c_size_t, C.POINTER(C.c_int)]
    simple.pa_simple_get_latency.restype = C.c_uint64
    for name in ("drain", "flush", "get_latency"):
        getattr(simple, "pa_simple_" + name).argtypes = [C.c_void_p, C.POINTER(C.c_int)]
    simple.pa_simple_free.argtypes = [C.c_void_p]
    return simple, pulse


def level(samples, hertz, rate=48000):
    """Amplitude of one tone, 1 is full scale."""
    step = 2 * math.pi * hertz / rate
    a = sum(v * math.cos(i * step) for i, v in enumerate(samples))
    b = sum(v * math.sin(i * step) for i, v in enumerate(samples))
    return 2 * math.hypot(a, b) / max(1, len(samples))


class Server:
    def __init__(self, binary, folder, wrapper=(), **env):
        self.out = folder / "out.raw"
        self.out.unlink(missing_ok=True)
        path = folder / "sound"
        self.wrapped = bool(wrapper)
        env = {k: v for k, v in os.environ.items() if k != "DISPLAY"} | {"SOUND_OUT": str(self.out)} | env
        self.process = subprocess.Popen([*wrapper, binary, path, "Test"], stdout=subprocess.PIPE, env=env)
        assert self.process.stdout.read(1) == b"r"
        assert path.stat().st_mode & 0o777 == 0o700
        os.environ["PULSE_SERVER"] = f"unix:{path}/native"

    def __enter__(self):
        return self

    def __exit__(self, *_):
        assert self.process.poll() is None, "the server has crashed"
        self.process.kill()
        self.process.wait()
        if self.wrapped:
            subprocess.run(["pkill", "-f", str(self.out.parent / "sound")])

    def heard(self):
        pcm = array.array("h", self.out.read_bytes())
        return [v / 32768 for v in pcm[0::2]], [v / 32768 for v in pcm[1::2]]


def tone(fmt, rate, channels, seconds, hertz):
    data = bytearray()
    for i in range(int(rate * seconds)):
        v = 0.5 * math.sin(2 * math.pi * hertz * i / rate)
        if fmt == F32:
            one = array.array("f", [v]).tobytes()
        elif fmt == U8:
            one = bytes([int(128 + v * 127)])
        elif fmt == S24:
            one = int(v * 8388607).to_bytes(3, "little", signed=True)
        else:
            one = int(v * 32767).to_bytes(2, "little", signed=True)
        data += one * channels
    return bytes(data)


def connect(simple, direction, spec, device=None, buffer=None):
    error = C.c_int()
    s = simple.pa_simple_new(None, b"Test", direction, device, b"tone", C.byref(spec), None,
                             C.byref(buffer) if buffer else None, C.byref(error))
    assert s, f"no connection: {error.value}"
    return s


def play(simple, spec, data, buffer=None):
    error = C.c_int()
    s = connect(simple, PLAYBACK, spec, buffer=buffer)
    begin = time.monotonic()
    assert simple.pa_simple_write(s, data, len(data), C.byref(error)) == 0, error.value
    assert simple.pa_simple_get_latency(s, C.byref(error)) < 3_000_000 and not error.value
    assert simple.pa_simple_drain(s, C.byref(error)) == 0, error.value
    simple.pa_simple_free(s)
    return time.monotonic() - begin


def record(simple, spec, seconds, size, device=None, buffer=None):
    error = C.c_int()
    s = connect(simple, RECORD, spec, device, buffer)
    data = C.create_string_buffer(int(spec.rate * seconds) * size)
    assert simple.pa_simple_read(s, data, len(data), C.byref(error)) == 0, error.value
    simple.pa_simple_free(s)
    return data.raw


def check_playback(simple, binary, folder):
    for fmt, rate, channels in ((F32, 48000, 2), (S16, 44100, 2), (U8, 8000, 1), (S24, 96000, 6)):
        with Server(binary, folder) as server:
            took = play(simple, Spec(fmt, rate, channels), tone(fmt, rate, channels, 1, 440))
            left, right = server.heard()
            loud = [abs(v) for v in left]
            first = next(i for i, v in enumerate(loud) if v > 0.01)
            middle = left[first + 4800:first + 4800 + 24000]
            print(f"format {fmt}, {rate} Hz, {channels} channels: level {level(middle, 440):.3f}, {took:.2f} s")
            assert abs(level(middle, 440) - 0.5) < 0.05
            assert max(abs(a - b) for a, b in zip(left, right)) < 0.001
            # Nothing is lost, and nothing else is heard.
            assert abs(sum(v > 0.001 for v in loud) / 48000 - 1) < 0.03
            noise = sum(v * v for v in middle) / len(middle) - level(middle, 440) ** 2 / 2
            assert noise < 1e-4, noise
        # A busy computer can stop the test for a moment, but not every time.
        times = [took]
        while times[-1] >= 1.6 and len(times) < 4:
            with Server(binary, folder):
                times.append(play(simple, Spec(fmt, rate, channels), tone(fmt, rate, channels, 1, 440)))
        assert min(times) > 0.8 and times[-1] < 1.6, times


def check_recording(simple, binary, folder):
    short = Buffer(0xffffffff, 0xffffffff, 0xffffffff, 0xffffffff, 4800)
    with Server(binary, folder):
        pcm = array.array("h", record(simple, Spec(S16, 44100, 1), 1.0, 2, buffer=short))
        got = [v / 32768 for v in pcm[22050:]]
        print(f"microphone: level {level(got, 1000, 44100):.3f}")
        assert abs(level(got, 1000, 44100) - 16000 / 32768) < 0.03
        # A program may stop and begin again, for example with other settings.
        pcm = array.array("h", record(simple, Spec(S16, 48000, 1), 0.6, 2, buffer=short))
        assert abs(level([v / 32768 for v in pcm[14400:]], 1000) - 16000 / 32768) < 0.03
    with Server(binary, folder, SOUND_REFUSE="1"):
        # A program without a consent hears silence, in time.
        begin = time.monotonic()
        assert not any(record(simple, Spec(S16, 48000, 2), 0.5, 4))
        assert 0.3 < time.monotonic() - begin < 1.0
    with Server(binary, folder, SOUND_REFUSE="1"):
        # Without a consent the monitor still has the sound of the program itself.
        spec = Spec(F32, 48000, 2)
        data = tone(F32, 48000, 2, 1.5, 440)
        s = connect(simple, PLAYBACK, spec, buffer=Buffer(0xffffffff, len(data), 4800, 0xffffffff, 0xffffffff))
        simple.pa_simple_write(s, data, len(data), None)
        pcm = array.array("f", record(simple, spec, 0.4, 8, b"anyos_output.monitor", short))
        print(f"monitor: level {level(pcm[0::2][9600:], 440):.3f}")
        if abs(level(pcm[0::2][9600:], 440) - 0.5) >= 0.05:
            print([round(max(map(abs, pcm[i:i + 960])), 2) for i in range(0, len(pcm), 960)])
            raise AssertionError
        simple.pa_simple_free(s)


def check_system(simple, binary, folder):
    """The monitor has the sound of all programs once the user has allowed it."""
    short = Buffer(0xffffffff, 0xffffffff, 0xffffffff, 0xffffffff, 4800)
    spec, name = Spec(F32, 48000, 1), b"anyos_output.monitor"
    asked = folder / "asked"

    def monitor(seconds):
        begin = time.monotonic()
        pcm = array.array("f", record(simple, spec, seconds, 4, name, short))
        return pcm, time.monotonic() - begin

    with Server(binary, folder, SOUND_ASKED=str(asked)):
        pcm, _ = monitor(0.8)
        print(f"system: level {level(pcm[14400:], 2000):.3f}")
        assert abs(level(pcm[14400:], 2000) - 16000 / 32768) < 0.03
    assert asked.read_text() == "system\n", "one question, for the system only"
    with Server(binary, folder, SOUND_PAUSE="1"):
        # Pauses belong in the recording, which stays as long as the time.
        pcm, took = monitor(2.4)
        loud = sum(max(map(abs, pcm[i:i + 480])) > 0.1 for i in range(0, len(pcm), 480)) / 240
        print(f"system with pauses: {took:.2f} s for 2.4 s, {loud:.0%} loud")
        assert 2.2 < took < 2.8 and 0.35 < loud < 0.65
    with Server(binary, folder, SOUND_LATE="1"):
        # Late sound is complete, no silence takes its place.
        pcm, took = monitor(2.4)
        begin = next(i for i, x in enumerate(pcm) if x)
        holes = sum(max(map(abs, pcm[i:i + 480])) < 0.1 for i in range(begin, len(pcm) - 480, 480))
        print(f"system, late: {took:.2f} s for 2.4 s, {holes} holes")
        assert holes == 0
    with Server(binary, folder, SOUND_REFUSE="1"):
        # Refused: the own sound stays, nothing of the others.
        pcm, took = monitor(0.6)
        assert not any(pcm) and 0.4 < took < 1.1


def check_questions(pulse, binary, folder):
    """The answers must be readable for the library, which is strict."""
    pulse.pa_mainloop_new.restype = pulse.pa_mainloop_get_api.restype = C.c_void_p
    pulse.pa_context_new.restype = C.c_void_p
    pulse.pa_mainloop_get_api.argtypes = pulse.pa_mainloop_free.argtypes = [C.c_void_p]
    pulse.pa_context_new.argtypes = [C.c_void_p, C.c_char_p]
    pulse.pa_context_connect.argtypes = [C.c_void_p, C.c_char_p, C.c_int, C.c_void_p]
    pulse.pa_mainloop_iterate.argtypes = [C.c_void_p, C.c_int, C.c_void_p]
    for name in ("get_state", "disconnect", "errno", "unref"):
        getattr(pulse, "pa_context_" + name).argtypes = [C.c_void_p]
    with Server(binary, folder):
        loop = pulse.pa_mainloop_new()
        context = pulse.pa_context_new(pulse.pa_mainloop_get_api(loop), b"Questions")
        assert pulse.pa_context_connect(context, None, 0, None) == 0

        def wait(done):
            end = time.monotonic() + 3
            while not done():
                assert time.monotonic() < end, f"no answer, error {pulse.pa_context_errno(context)}"
                pulse.pa_mainloop_iterate(loop, 0, None)
                time.sleep(0.002)

        wait(lambda: pulse.pa_context_get_state(context) == 4)
        kind = C.CFUNCTYPE(None, C.c_void_p, C.c_void_p, C.c_int, C.c_void_p)
        counts = {"sink": 1, "source": 2, "client": 1, "module": 0, "card": 0,
                  "sink_input": 0, "source_output": 0, "sample": 0}
        for name, count in counts.items():
            seen = []
            callback = kind(lambda _c, _i, last, _u: seen.append(last))
            ask = getattr(pulse, f"pa_context_get_{name}_info_list")
            ask.argtypes, ask.restype = [C.c_void_p, kind, C.c_void_p], C.c_void_p
            assert ask(context, callback, None)
            wait(lambda: seen and seen[-1])
            assert seen == [0] * count + [1], (name, seen)
        names = []
        server = C.CFUNCTYPE(None, C.c_void_p, C.POINTER(C.c_char_p), C.c_void_p)
        callback = server(lambda _c, info, _u: names.append(info[3]))
        pulse.pa_context_get_server_info.argtypes = [C.c_void_p, server, C.c_void_p]
        pulse.pa_context_get_server_info(context, callback, None)
        wait(lambda: names)
        assert names == [b"PulseAudio (on anyOS)"], names
        pulse.pa_context_disconnect(context)
        pulse.pa_context_unref(context)
        pulse.pa_mainloop_free(loop)
        print("questions: all answered")


def check_garbage(binary, folder):
    """Wrong packets end their own connection and nothing else."""
    import random, socket
    random.seed(1)
    with Server(binary, folder) as server:
        path = os.environ["PULSE_SERVER"][5:]
        hello = (b"L\0\0\0\x08L\0\0\0\x01L\0\0\0\x20x\0\0\x01\0" + bytes(256), b"L\0\0\0\x09L\0\0\0\x02PN")
        for _ in range(400):
            with socket.socket(socket.AF_UNIX) as s:
                s.connect(path)
                try:
                    for body in hello:
                        s.sendall(len(body).to_bytes(4, "big") + b"\xff" * 4 + bytes(12) + body)
                    for _ in range(20):
                        body = b"L" + random.randrange(104).to_bytes(4, "big") + b"L\0\0\0\x05"
                        for _ in range(random.randrange(30)):
                            body += random.choice((b"L" + random.randbytes(4), b"L\0\0\0\0", b"L\xff\xff\xff\xff",
                                                   b"a\x03\x02\0\0\xbb\x80", b"m\x02\x01\x02", b"v\x02" + bytes(8),
                                                   b"N", b"0", b"1", b"PN", b"tx\0", random.randbytes(3)))
                        channel = random.choice((b"\xff" * 4, random.randrange(900).to_bytes(4, "big")))
                        s.sendall(len(body).to_bytes(4, "big") + channel + random.choice((bytes(12), random.randbytes(12))) + body)
                except (BrokenPipeError, ConnectionResetError):
                    pass
            assert server.process.poll() is None, "the server has crashed"
        print("wrong packets: the server still runs")


def check_symbols(files, source, folder):
    """The program also has to start with the C library of Debian Bookworm."""
    binary = folder / "plain"
    subprocess.run([os.environ.get("CC", "cc"), "-std=c11", "-O2", f"-I{source}", *files, source / "device.c",
                    "-lxcb", "-lm", "-o", binary], check=True)
    text = subprocess.check_output(["objdump", "-T", binary], text=True)
    newer = [line for line in text.splitlines()
             if (at := line.find("(GLIBC_2.")) > 0 and int(line[at + 9:].split(")")[0].split(".")[0]) > 36]
    assert not newer, newer


TRY = "import lxe_sound as t; s, _ = t.library(); s.pa_simple_free(t.connect(s, t.RECORD, t.Spec(t.S16, 48000, 2){}))"


def check_strangers(binary, folder):
    """A consent is for one program. Others of the same user get no recording."""
    def runs(code, before=()):
        env = os.environ | {"PYTHONPATH": str(ROOT / "tests/audio")}
        return subprocess.run([*before, sys.executable, "-c", code], env=env, capture_output=True, text=True)

    with Server(binary, folder):
        assert runs(TRY.format("")).returncode == 0
        # A child of a child.
        assert runs(f"import subprocess, sys; sys.exit(subprocess.call([sys.executable, '-c', {TRY.format('')!r}]))").returncode == 0
    # Here a shell is the program, so this test is a stranger.
    with Server(binary, folder, ("sh", "-c", '"$0" "$@"; true')):
        stranger = runs(TRY.format(""))
        assert stranger.returncode and "no connection: 1" in stranger.stderr, stranger.stderr
        assert runs(TRY.format(", b'anyos_output.monitor'")).returncode
    print("strangers: no recording")


def check_left_over(binary, folder):
    """Directories of programs that have ended go, those of others stay."""
    ended = subprocess.Popen(["true"])
    ended.wait()
    old, other = folder / f"pulse.{ended.pid}", folder / f"pulse.{os.getpid()}"
    for path in old, other:
        path.mkdir()
        (path / "native").touch()
    with Server(binary, folder):
        assert not old.exists() and (other / "native").exists()


def main():
    with tempfile.TemporaryDirectory() as name:
        folder = pathlib.Path(name)
        binary = folder / "lxe-sound"
        source = ROOT / "bin/lxe/linux/sound"
        files = [f for f in source.glob("*.c") if f.name != "device.c"]
        subprocess.run([os.environ.get("CC", "cc"), "-std=c11", "-O1", "-g", "-Wall", "-Wextra", "-Werror",
                        "-fsanitize=address,undefined", "-fno-sanitize-recover=all", f"-I{source}", *files,
                        ROOT / "tests/audio/lxe_sound_device.c", "-lxcb", "-lm", "-o", binary], check=True)
        check_symbols(files, source, folder)
        check_left_over(binary, folder)
        check_garbage(binary, folder)
        found = library()
        if not found:
            print("libpulse is not installed, only the packets were tested")
            return
        os.environ["HOME"] = name  # the library writes a cookie
        simple, pulse = found
        check_strangers(binary, folder)
        check_questions(pulse, binary, folder)
        check_playback(simple, binary, folder)
        check_recording(simple, binary, folder)
        check_system(simple, binary, folder)


if __name__ == "__main__":
    sys.exit(main())
