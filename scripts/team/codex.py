"""Talks to the Codex service of this computer (`codex app-server daemon`).

JSON messages in WebSocket frames over its Unix socket. The service holds the
sign-in, this file never sees it.
"""
import base64
import json
import os
from pathlib import Path
import select
import socket
import struct

SOCKET = Path.home() / ".codex/app-server-control/app-server-control.sock"
MODEL, EFFORT = "gpt-6.3-astra", "medium"


class Refused(Exception):
    """The service answered with an error."""


class Service:
    def __init__(self, path=SOCKET, timeout=30):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(timeout)
        self.buffer, self.number = b"", 0
        self.events = []  # what the service told between two answers
        self.socket.connect(os.path.realpath(path))
        key = base64.b64encode(os.urandom(16)).decode()
        self.socket.sendall((f"GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                             f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
        while b"\r\n\r\n" not in self.buffer:
            self._more()
        head, self.buffer = self.buffer.split(b"\r\n\r\n", 1)
        if b" 101" not in head.split(b"\r\n")[0]:
            raise OSError("the Codex service refused the connection")
        self.call("initialize", clientInfo=dict(name="anyos-team", title="anyOS team", version="1"),
                  capabilities=dict(experimentalApi=True))
        self._send(1, json.dumps(dict(jsonrpc="2.0", method="initialized")).encode())

    def close(self):
        self.socket.close()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def _more(self):
        data = self.socket.recv(1 << 16)
        if not data:
            raise OSError("the Codex service closed the connection")
        self.buffer += data

    def _take(self, count):
        while len(self.buffer) < count:
            self._more()
        data, self.buffer = self.buffer[:count], self.buffer[count:]
        return data

    def _send(self, kind, data):
        size, mask = len(data), os.urandom(4)
        head = bytes([0x80 | kind])
        if size < 126:
            head += bytes([0x80 | size])
        elif size < 1 << 16:
            head += bytes([0x80 | 126]) + struct.pack(">H", size)
        else:
            head += bytes([0x80 | 127]) + struct.pack(">Q", size)
        self.socket.sendall(head + mask + bytes(c ^ mask[i & 3] for i, c in enumerate(data)))

    def _receive(self):
        whole = b""
        while True:
            first, second = self._take(2)
            size = second & 127
            if size == 126:
                size, = struct.unpack(">H", self._take(2))
            elif size == 127:
                size, = struct.unpack(">Q", self._take(8))
            data, kind = self._take(size), first & 15
            if kind == 9:
                self._send(10, data)
            elif kind == 8:
                raise OSError("the Codex service closed the connection")
            elif kind in (0, 1, 2):
                whole += data
                if first & 0x80:
                    return json.loads(whole)

    def _note(self, message):
        if "id" in message and "method" in message:
            # A question for the person in front of the screen. There is none.
            self._send(1, json.dumps(dict(jsonrpc="2.0", id=message["id"], error=dict(
                code=-32601, message="nobody can answer here"))).encode())
        elif "method" in message:
            self.events.append(message)

    def call(self, method, **values):
        self.number += 1
        number = self.number
        self._send(1, json.dumps(dict(jsonrpc="2.0", id=number, method=method, params=values)).encode())
        while True:
            message = self._receive()
            if message.get("id") == number and "method" not in message:
                if "error" in message:
                    raise Refused(message["error"].get("message", "unknown error"))
                return message["result"]
            self._note(message)

    def wait(self, seconds):
        """Events of the service, at the latest after `seconds`."""
        if not self.events and (self.buffer or select.select([self.socket], [], [], seconds)[0]):
            self._note(self._receive())
            while self.buffer or select.select([self.socket], [], [], 0)[0]:
                self._note(self._receive())
        events, self.events = self.events, []
        return events

    # ---- threads ----

    def start(self, name, folder, rules):
        thread = self.call("thread/start", cwd=str(folder), model=MODEL, developerInstructions=rules,
                           config=dict(model_reasoning_effort=EFFORT))["thread"]
        self.call("thread/name/set", threadId=thread["id"], name=name)
        return thread["id"]

    def join(self, thread):
        """From now on the events of this thread arrive here. Returns its running turn or None."""
        turns = self.call("thread/resume", threadId=thread, excludeTurns=False)["thread"].get("turns") or []
        return turns[-1]["id"] if turns and turns[-1].get("status") == "inProgress" else None

    def tell(self, thread, text, turn=None):
        """Into the running turn, otherwise as a new one. Returns the turn."""
        words = [dict(type="text", text=text)]
        if turn:
            try:
                return self.call("turn/steer", threadId=thread, expectedTurnId=turn, input=words)["turnId"]
            except Refused:
                pass  # it has just ended
        return self.call("turn/start", threadId=thread, input=words, model=MODEL, effort=EFFORT)["turn"]["id"]
