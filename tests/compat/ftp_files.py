"""A small FTP server for tests: one folder, passive transfers over one fixed
port, so that a guest needs only two forwarded ports. Every name and password
is taken. `log` keeps the commands."""
from pathlib import Path
import os
import socket
import socketserver
import sys
import threading
import time


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = daemon_threads = True

    def __init__(self, root, shown=("10.0.2.100", 2100)):
        """`shown` is the address of the transfers as the guest sees it."""
        super().__init__(("127.0.0.1", 0), Session)
        self.root, self.shown, self.log = Path(root).resolve(), shown, []
        self.transfers = socket.create_server(("127.0.0.1", 0))
        self.transfers.settimeout(20)
        self.port, self.data_port = self.server_address[1], self.transfers.getsockname()[1]
        threading.Thread(target=self.serve_forever, daemon=True).start()

    def netdev(self):
        host, data = self.shown
        relay = f"{sys.executable} {Path(__file__).resolve()}"
        return (f"user,id=n0,restrict=on,ipv6=off,guestfwd=tcp:{host}:21-cmd:{relay} {self.port},"
                f"guestfwd=tcp:{host}:{data}-cmd:{relay} {self.data_port}")


class Session(socketserver.StreamRequestHandler):
    def say(self, text):
        self.wfile.write(text.encode() + b"\r\n")

    def path(self, name):
        full = (self.server.root / (self.at + "/" + name if not name.startswith("/") else name).lstrip("/")).resolve()
        if full != self.server.root and self.server.root not in full.parents:
            raise PermissionError(name)
        return full

    def transfer(self, work):
        self.say("150 Here it comes")
        link = self.server.transfers.accept()[0]
        try:
            work(link)
            link.shutdown(socket.SHUT_WR)
            while link.recv(4096):  # the relay may end only after the last byte
                pass
        except OSError:
            pass
        finally:
            link.close()
        self.say("226 Done")

    def listing(self, folder, facts):
        lines = []
        for p in sorted(folder.iterdir()):
            s = p.stat()
            if facts:
                stamp = time.strftime("%Y%m%d%H%M%S", time.gmtime(s.st_mtime))
                lines.append(f"type={'dir' if p.is_dir() else 'file'};size={s.st_size};modify={stamp};UNIX.mode=0644; {p.name}")
            else:
                stamp = time.strftime("%b %d %H:%M", time.gmtime(s.st_mtime))
                lines.append(f"{'d' if p.is_dir() else '-'}rw-r--r-- 1 user user {s.st_size} {stamp} {p.name}")
        return "".join(line + "\r\n" for line in lines).encode()

    def handle(self):
        self.at, start, old = "/", 0, None
        self.say("220 Test files")
        for line in self.rfile:
            word, _, rest = line.decode(errors="replace").strip().partition(" ")
            word = word.upper()
            self.server.log.append(f"{word} {'' if word == 'PASS' else rest}".strip())
            try:
                if word == "USER":
                    self.say("331 Password?")
                elif word == "PASS":
                    self.say("230 Welcome")
                elif word == "FEAT":
                    self.say("211-Features\r\n MLSD\r\n UTF8\r\n SIZE\r\n REST STREAM\r\n211 End")
                elif word in ("TYPE", "OPTS", "NOOP", "MODE", "STRU", "CLNT", "MFMT", "SITE"):
                    self.say("200 Good")
                elif word == "SYST":
                    self.say("215 UNIX Type: L8")
                elif word in ("PWD", "XPWD"):
                    self.say(f'257 "{self.at}"')
                elif word in ("CWD", "CDUP"):
                    p = self.path(".." if word == "CDUP" else rest)
                    if not p.is_dir():
                        raise FileNotFoundError(rest)
                    self.at = "/" + str(p.relative_to(self.server.root)).strip(".")
                    self.say("250 Good")
                elif word == "PASV":
                    host, port = self.server.shown
                    self.say(f"227 Passive ({host.replace('.', ',')},{port >> 8},{port & 255})")
                elif word in ("LIST", "MLSD", "NLST"):
                    folder = self.path("" if rest.startswith("-") else rest)
                    data = self.listing(folder, word == "MLSD")
                    self.transfer(lambda link: link.sendall(data))
                elif word == "SIZE":
                    self.say(f"213 {self.path(rest).stat().st_size}")
                elif word == "REST":
                    start = int(rest)
                    self.say("350 Go on")
                elif word == "RETR":
                    data, start = self.path(rest).read_bytes()[start:], 0
                    self.transfer(lambda link: link.sendall(data))
                elif word == "STOR":
                    with self.path(rest).open("wb") as f:
                        self.say("150 Send")
                        link = self.server.transfers.accept()[0]
                        while part := link.recv(65536):
                            f.write(part)
                        link.close()
                    self.say("226 Done")
                elif word == "MKD":
                    self.path(rest).mkdir()
                    self.say(f'257 "{rest}"')
                elif word == "DELE":
                    self.path(rest).unlink()
                    self.say("250 Gone")
                elif word == "RNFR":
                    old = self.path(rest)
                    self.say("350 To what?")
                elif word == "RNTO":
                    old.rename(self.path(rest))
                    self.say("250 Renamed")
                elif word == "QUIT":
                    self.say("221 Bye")
                    return
                else:
                    self.say("502 Not here")
            except (OSError, ValueError, AttributeError) as error:
                self.say(f"550 {type(error).__name__}")


def relay(port):
    """Joins standard input and output with a port of this computer. Unlike nc
    it ends with the server, which is how a guest learns that a file is complete."""
    link = socket.create_connection(("127.0.0.1", port))

    def send():
        while part := os.read(0, 65536):
            link.sendall(part)
        link.shutdown(socket.SHUT_WR)
    threading.Thread(target=send, daemon=True).start()
    while part := link.recv(65536):
        while part:
            part = part[os.write(1, part):]
    os._exit(0)


if __name__ == "__main__":
    relay(int(sys.argv[1]))
