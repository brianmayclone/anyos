"""Private Ethernet peer for QEMU socket netdev. No external traffic."""
from struct import pack, unpack, unpack_from
import time

SERVER = bytes.fromhex("020000000022")
CLIENT = bytes.fromhex("525400123456")
IP = bytes([192, 0, 2, 1])
LEASE = bytes([192, 0, 2, 8])


def checksum(data):
    data += bytes(len(data) % 2)
    total = sum(unpack(f"!{len(data) // 2}H", data))
    while total > 65535:
        total = (total & 65535) + (total >> 16)
    return pack("!H", 65535 - total)


def ip_packet(proto, payload, broadcast=False):
    dest = b'\xff' * 4 if broadcast else LEASE
    header = pack('!BBHHHBBH4s4s', 69, 0, 20 + len(payload), 1, 0, 64, proto, 0, IP, dest)
    return ((b'\xff' * 6 if broadcast else CLIENT) + SERVER + b'\x08\x00' +
            header[:10] + checksum(header) + header[12:] + payload)


def udp(source, dest, data):
    return ip_packet(17, pack('!4H', source, dest, len(data) + 8, 0) + data, source == 67)


def echo(kind, seq, variable_count=256):
    body = pack('!BBHHH', kind, 0, 0, 5, seq) + (bytes(range(251)) * (seq % 5 + 1) if seq < variable_count else bytes(18))
    return body[:2] + checksum(body) + body[4:]


class Peer:
    def __init__(self, sock, variable_count=256):
        self.variable_count = variable_count
        self.socket = sock
        # Callers use select() between frames. Leave the next frame in the socket.
        self.sockfile = sock.makefile('rb', buffering=0)
        self.dns = False
        self.pings = 0
        self.leases = 0
        self.reply_sources = {}
        self.replies = set()

    def send(self, data):
        data = data.ljust(60, b'\0')
        self.socket.sendall(pack('!I', len(data)) + data)

    def answer(self, kind, client, broadcast):
        """Kind and more options of a DHCP answer, or None to stay silent"""
        return {1: 2, 3: 5}[kind], b''

    def lease(self):
        previous = self.leases
        self.serve(lambda: self.leases > previous)

    def _read_exact(self, size, deadline):
        data = bytearray()
        while len(data) < size:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("Ethernet frame deadline expired")
            self.socket.settimeout(remaining)
            part = self.sockfile.read(size - len(data))
            if not part:
                raise EOFError(f"Ethernet stream ended after {len(data)} of {size} bytes")
            data.extend(part)
        return bytes(data)

    def serve(self, done, timeout=30):
        deadline = time.monotonic() + timeout
        while not done():
            size, = unpack('!I', self._read_exact(4, deadline))
            assert 14 <= size <= 1518
            frame = self._read_exact(size, deadline)
            assert frame[6:12] == CLIENT
            if frame[12:14] == b'\x08\x06' and frame[20:22] == b'\0\1' and frame[38:42] == IP:
                self.send(CLIENT + SERVER + frame[12:20] + b'\0\2' + SERVER + IP + frame[22:32])
            if frame[12:14] != b'\x08\0':
                continue
            assert checksum(frame[14:34]) == b'\0\0'
            packet = frame[34:14 + unpack_from('!H', frame, 16)[0]]
            if frame[23] == 1 and frame[30:34] == IP:
                assert checksum(packet) == b'\0\0'
                if packet[0] == 0:
                    seq, = unpack_from('!H', packet, 6)
                    assert packet == echo(0, seq, self.variable_count)
                    self.reply_sources[seq] = frame[26:30]
                    self.replies.add(seq)
                elif packet[0] == 8:
                    reply = bytes(4) + packet[4:]
                    self.send(ip_packet(1, reply[:2] + checksum(reply) + reply[4:]))
                    self.pings += 1
            if frame[23] != 17:
                continue
            src, dst = unpack_from('!HH', packet)
            data = packet[8:]
            if dst == 67:
                answer = self.answer(data[242], data[12:16], frame[:6] == b'\xff' * 6)
                if not answer:
                    continue
                kind, more = answer
                reply = bytearray(300)
                reply[:8] = bytes([2]) + data[1:8]
                reply[16:24] = LEASE + IP
                reply[28:34] = CLIENT
                options = (data[236:240] + bytes([53, 1, kind, 54, 4]) + IP +
                           bytes([1, 4, 255, 255, 255, 0, 3, 4]) + IP + bytes([6, 4]) + IP + more + bytes([255]))
                reply[236:236 + len(options)] = options
                # Who asks from its address gets the answer there.
                answer = pack('!4H', 67, 68, len(reply) + 8, 0) + reply
                self.send(ip_packet(17, answer, data[12:16] == bytes(4)))
                if kind == 5:
                    self.leases += 1
            elif dst == 53 and data[12:].startswith(b'\x03nic\x04test\0'):
                answer = data[:2] + pack('!5H', 0x8180, 1, 1, 0, 0) + data[12:26]
                answer += pack('!HHHIH', 0xc00c, 1, 1, 60, 4) + IP
                self.send(udp(53, src, answer))
                self.dns = True

    def exercise(self, guest):
        guest.key('right')
        time.sleep(.5)
        guest.key('ret')
        guest.wait(rb"authenticated as root|authentication complete, uid=0|dock: screen_size=")
        time.sleep(3.5)
        guest.open_terminal()
        guest.enter('ping nic.test')
        self.serve(lambda: self.dns and self.pings >= 4, 15)
        guest.wait(rb'4 packets transmitted, 4 received, 0 lost', 5)
        print("PASS isolated DNS and four guest pings")
        self.variable_echoes()

    def variable_echoes(self):
        self.replies = set()
        for start in range(0, self.variable_count, 8):
            batch = range(start, start + 8)
            for seq in batch:
                self.send(ip_packet(1, echo(8, seq, self.variable_count)))
            try:
                self.serve(lambda: self.replies.issuperset(batch), 4)
            except TimeoutError as error:
                missing = sorted(set(batch) - self.replies)
                raise TimeoutError(f"received {len(self.replies)}/{self.variable_count} echoes, "
                                   f"missing sequences {missing}") from error
            if self.variable_count > 4096 and (start + 8) % 4096 == 0:
                print(f"PASS echo sequences {start + 8 - 4096} through {start + 7}", flush=True)
        assert self.replies == set(range(self.variable_count))
        print(f"PASS {self.variable_count} variable-size bidirectional echo frames after reconnect")
