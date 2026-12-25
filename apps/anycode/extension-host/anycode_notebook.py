"""Runs the cells of a notebook. Talks to anyOS Studio in lines of JSON.

In:  {"folder": "/home/..."} first, {"run": 1, "code": "..."}, {"complete": 2, "code": "...", "at": 5},
     {"interrupt": true}, {"input": "..."}
Out: {"ready": "3.11.2"}, {"id": 1, "started": true},
     {"id": 1, "output": {...}} as notebooks store it, {"id": 1, "clear": false},
     {"id": 1, "update": "name", "output": {...}}, {"id": 1, "ask": "Name: ", "secret": false},
     {"id": 1, "done": 3, "good": true}, {"id": 2, "matches": [...], "from": 0}
"""
import base64
import builtins
import getpass
import io
import json
import os
import queue
import signal
import sys
import threading

LONGEST_TEXT = 1024 * 1024
CELLS = queue.Queue()
ANSWERS = queue.Queue()


class Line:
    """The connection to the window. Programs of the cells never see it."""

    def __init__(self):
        self.out = os.fdopen(os.dup(1), "wb", buffering=0)
        self.input = os.fdopen(os.dup(0), "rb")
        self.lock = threading.RLock()
        self.cell = None
        self.kind = None
        self.text = []
        self.room = LONGEST_TEXT
        nothing = os.open(os.devnull, os.O_RDONLY)
        os.dup2(nothing, 0)
        os.close(nothing)

    def send(self, message):
        data = json.dumps(message, default=str).encode() + b"\n"
        with self.lock:
            while data:
                data = data[self.out.write(data):]

    def tell(self, **message):
        with self.lock:
            self.flush()
            self.send({"id": self.cell, **message})

    def begin(self, cell):
        with self.lock:
            self.cell, self.room = cell, LONGEST_TEXT
            self.send({"id": cell, "started": True})

    def write(self, kind, text):
        """Short pieces are sent together."""
        with self.lock:
            if not text or self.room <= 0:
                return
            if kind != self.kind:
                self.flush()
            if len(text) > self.room:
                text = text[: self.room] + "\n[...]\n"
            self.room -= len(text)
            self.kind = kind
            self.text.append(text)
            if len(self.text) > 200:
                self.flush()

    def flush(self):
        with self.lock:
            text, self.text = "".join(self.text), []
            if text:
                self.send({"id": self.cell, "output": {"output_type": "stream", "name": self.kind, "text": text}})


line = Line()


class Stream(io.TextIOBase):
    """What Python itself prints."""

    encoding = "utf-8"
    errors = "replace"

    def __init__(self, kind, number):
        self.kind, self.number = kind, number

    name = property(lambda self: f"<{self.kind}>")

    def writable(self):
        return True

    def fileno(self):
        return self.number

    def write(self, text):
        if not isinstance(text, str):
            raise TypeError(f"write() argument must be str, not {type(text).__name__}")
        line.write(self.kind, text)
        return len(text)

    def flush(self):
        line.flush()


class Pipe:
    """What other programs and libraries in C print."""

    MARK = b"\0anycode\0"

    def __init__(self, kind, number):
        self.kind, self.number = kind, number
        self.source, sink = os.pipe()
        os.dup2(sink, number)
        os.close(sink)
        self.empty = threading.Event()
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        import codecs

        decoder = codecs.getincrementaldecoder("utf-8")("replace")
        rest = b""
        while data := os.read(self.source, 65536):
            data = rest + data
            rest = b""
            while self.MARK in data:
                before, data = data.split(self.MARK, 1)
                line.write(self.kind, decoder.decode(before))
                self.empty.set()
            # A mark may arrive in two pieces.
            for size in range(len(self.MARK) - 1, 0, -1):
                if data.endswith(self.MARK[:size]):
                    data, rest = data[:-size], data[-size:]
                    break
            line.write(self.kind, decoder.decode(data))

    def drain(self):
        self.empty.clear()
        os.write(self.number, self.MARK)
        self.empty.wait(2)


def storable(data):
    """Pictures become text, as notebooks keep them."""
    out = {}
    for kind, value in data.items():
        if isinstance(value, bytes):
            value = base64.b64encode(value).decode()
        out[kind] = value
    return out


def make_shell():
    from IPython.core.displayhook import DisplayHook
    from IPython.core.displaypub import DisplayPublisher
    from IPython.core.interactiveshell import InteractiveShell
    from traitlets.config import Config

    class Shown(DisplayPublisher):
        def publish(self, data, metadata=None, source=None, *, transient=None, update=False, **_):
            output = {"output_type": "display_data", "data": storable(data), "metadata": metadata or {}}
            name = (transient or {}).get("display_id")
            if update:
                line.tell(update=name, output=output)
            else:
                line.tell(output=output, **({"name": name} if name else {}))

        def clear_output(self, wait=False):
            line.tell(clear=bool(wait))

    class Result(DisplayHook):
        def write_output_prompt(self):
            pass

        def write_format_data(self, data, metadata=None):
            line.tell(
                output={
                    "output_type": "execute_result",
                    "execution_count": self.prompt_count,
                    "data": storable(data),
                    "metadata": metadata or {},
                }
            )

        def finish_displayhook(self):
            sys.stdout.flush()

    class Shell(InteractiveShell):
        display_pub_class = Shown
        displayhook_class = Result

        def _showtraceback(self, kind, value, lines):
            output = {"output_type": "error", "ename": kind.__name__, "evalue": str(value), "traceback": list(lines)}
            line.tell(output=output)

        def ask_exit(self):
            self.leaving = True

    config = Config()
    config.InteractiveShell.colors = "NoColor"
    # Suggestions come from the values that exist.
    config.IPCompleter.use_jedi = False
    config.HistoryManager.enabled = False
    config.HistoryManager.hist_file = ":memory:"
    shell = Shell.instance(config=config)
    shell.leaving = False
    shell.display_formatter.active_types = shell.display_formatter.format_types
    return shell


def ask(prompt="", secret=False):
    while not ANSWERS.empty():
        ANSWERS.get()
    line.tell(ask=str(prompt), secret=secret)
    answer = ANSWERS.get()
    line.write("stdout", f"{prompt}{'' if secret else answer}\n")
    return answer


def listen(main, busy):
    for text in line.input:
        try:
            message = json.loads(text)
        except ValueError:
            continue
        if message.get("interrupt"):
            if busy.is_set():
                signal.pthread_kill(main, signal.SIGINT)
        elif "input" in message:
            ANSWERS.put(message["input"])
        else:
            CELLS.put(message)
    os._exit(0)


def tick():
    """Shows what is printed while a cell runs."""
    wait = threading.Event()
    while not wait.wait(0.1):
        line.flush()


def complete(shell, message):
    code, at = message["code"], message["at"]
    start = code.rfind("\n", 0, at) + 1
    end = code.find("\n", at)
    row = code[start:] if end < 0 else code[start:end]
    text, matches = shell.complete(None, row, at - start)
    if not text.startswith("%"):
        matches = [m for m in matches if not m.startswith("%")]
    line.send({"id": message["complete"], "matches": matches[:200], "from": at - len(text)})


def main():
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    pipes = [Pipe("stdout", 1), Pipe("stderr", 2)]
    sys.stdout, sys.stderr = Stream("stdout", 1), Stream("stderr", 2)
    sys.path[0] = ""
    os.environ.setdefault("MPLBACKEND", "module://matplotlib_inline.backend_inline")
    os.environ.update(PAGER="cat", GIT_PAGER="cat", TERM="dumb")
    builtins.input = ask
    getpass.getpass = lambda prompt="Password: ", stream=None: ask(prompt, True)
    shell = make_shell()
    busy = threading.Event()
    threading.Thread(target=listen, args=(threading.get_ident(), busy), daemon=True).start()
    threading.Thread(target=tick, daemon=True).start()
    line.send({"ready": sys.version.split()[0]})
    while not shell.leaving:
        message = CELLS.get()
        if "folder" in message:
            try:
                os.chdir(message["folder"])
            except OSError:
                pass
            continue
        if "complete" in message:
            try:
                complete(shell, message)
            except Exception:
                line.send({"id": message["complete"], "matches": [], "from": message["at"]})
            continue
        if "run" not in message:
            continue
        line.begin(message["run"])
        good = False
        count = shell.execution_count
        signal.signal(signal.SIGINT, signal.default_int_handler)
        busy.set()
        try:
            good = shell.run_cell(message["code"], store_history=True).success
        except KeyboardInterrupt:
            line.tell(output={"output_type": "error", "ename": "KeyboardInterrupt", "evalue": "", "traceback": ["KeyboardInterrupt"]})
        finally:
            busy.clear()
            signal.signal(signal.SIGINT, signal.SIG_IGN)
        for pipe in pipes:
            pipe.drain()
        line.tell(done=count, good=good)


if __name__ == "__main__":
    main()
