# SPDX-License-Identifier: MIT
"""Replay guest address assignments without launching QEMU."""
import select
import socket
from struct import pack
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import xhci_hub as hub


class PeerFrames(unittest.TestCase):
    def test_second_frame_stays_visible_to_select(self):
        # Both packets arrive in one write while HID checks run.
        frame = bytes(6) + hub.CLIENT + b"\x86\xdd" + bytes(46)
        record = pack("!I", len(frame)) + frame
        local, remote = socket.socketpair()
        with local, remote:
            peer = hub.Peer(local)
            with peer.sockfile:
                remote.sendall(record * 2)
                peer.serve(Mock(side_effect=[False, True]), timeout=1)
                self.assertEqual(select.select([local], [], [], 0)[0], [local])
                peer.serve(Mock(side_effect=[False, True]), timeout=1)
                self.assertEqual(select.select([local], [], [], 0)[0], [])

    def test_split_header_and_payload(self):
        peer = hub.Peer(Mock())
        peer.sockfile.read.side_effect = [bytes(2), bytes([0, 60]), bytes(6),
                                          hub.CLIENT + b"\x86\xdd" + bytes(46)]
        peer.serve(Mock(side_effect=[False, True]), timeout=1)
        self.assertEqual([call.args[0] for call in peer.sockfile.read.call_args_list],
                         [4, 2, 60, 54])

    def test_partial_reads_share_the_original_deadline(self):
        peer = hub.Peer(Mock())
        peer.sockfile.read.side_effect = [pack("!I", 60), bytes(6)]
        with patch("ethernet_peer.time.monotonic", side_effect=[10, 10, 10.5, 11]):
            with self.assertRaises(TimeoutError):
                peer.serve(lambda: False, timeout=1)
        self.assertEqual(peer.sockfile.read.call_count, 2)

    def test_truncated_frame_is_not_consumed_as_complete(self):
        local, remote = socket.socketpair()
        with local, remote:
            peer = hub.Peer(local)
            with peer.sockfile:
                remote.sendall(pack("!I", 60) + bytes(6) + hub.CLIENT + b"\x86\xdd")
                remote.shutdown(socket.SHUT_WR)
                with self.assertRaises(EOFError):
                    peer.serve(Mock(side_effect=[False, True]), timeout=1)


class Reconnect(unittest.TestCase):
    def replay(self, sequences, source=hub.LEASE, leases=1):
        from ethernet_peer import SERVER, IP, checksum

        local, remote = socket.socketpair()
        with local, remote:
            peer = hub.Peer(local)
            peer.leases = leases
            with peer.sockfile:
                for seq in sequences:
                    packet = bytearray(hub.ip_packet(1, hub.echo(0, seq)))
                    packet[:12] = SERVER + hub.CLIENT
                    packet[26:34] = source + IP
                    packet[24:26] = bytes(2)
                    packet[24:26] = checksum(packet[14:34])
                    remote.sendall(pack("!I", len(packet)) + packet)
                remote.shutdown(socket.SHUT_WR)
                hub.check_reconnect(peer, 2)

    def test_second_cycle_ignores_old_replies(self):
        self.replay(range(8))

    def test_rejects_foreign_address(self):
        with self.assertRaisesRegex(RuntimeError, "unexpected address"):
            self.replay([4], source=bytes([192, 0, 2, 9]))

    def test_old_cycle_cannot_satisfy_next_request(self):
        peer = Mock(replies=set(range(4)))
        def no_new_frames(done, timeout):
            self.assertFalse(done())
            raise TimeoutError
        peer.serve.side_effect = no_new_frames
        with self.assertRaises(TimeoutError):
            hub.check_reconnect(peer, 2)

    def test_same_address_after_renewal(self):
        self.replay(range(4, 8), leases=2)


class DhcpExchange(unittest.TestCase):
    def replay(self, ip=b"10.77.1.15", last=b"DHCP: ACK received"):
        guest = Mock()
        guest.wait.side_effect = [line + b"\r\n" for line in (
            b"DHCP: DISCOVER sent", b"DHCP: OFFER received - IP " + ip,
            b"DHCP: REQUEST sent for " + ip, last)]
        hub.check_dhcp(guest, 1)

    def test_isolated_lease(self):
        self.replay()

    def test_wrong_network_or_interruption(self):
        for ip in (b"10.0.2.15", b"10.77.2.15", b"10.77.1.150"):
            with self.assertRaisesRegex(RuntimeError, "USB DHCP"):
                self.replay(ip)
        for last in (b"USB Ethernet removed", b"DHCP: DISCOVER sent"):
            with self.assertRaisesRegex(RuntimeError, "USB DHCP"):
                self.replay(last=last)


class EthernetCycles(unittest.TestCase):
    def replay(self, events):
        args = SimpleNamespace(dual_xhci=False, direct=True, nested=False,
                               ethernet=True, dhcp=False, at_boot=False)
        guest = Mock()
        guest.log.read_bytes.return_value = b"".join(
            (b"registered USB Ethernet" if addr > 0 else b"USB Ethernet removed")
            + b" (addr=%d)\n" % abs(addr) for addr in events)
        with patch.object(hub, "attach", side_effect=[1, 2, 3, 4, 5, 6]), \
                patch.object(hub, "detach"), patch.object(hub, "input_check"), \
                patch.object(hub, "check_desktop"):
            hub.exercise(args, guest, None)

    def test_matched_cycles(self):
        self.replay([3, -3, 6, -6])

    def test_count_alone_does_not_confirm_removal(self):
        for events in ([3, -3, 6, -3], [3, -30, 6, -6], [3, 6, -3, -6], [3, -3, 7, -7]):
            with self.subTest(events=events), self.assertRaisesRegex(RuntimeError, "Ethernet"):
                self.replay(events)


class HubAddresses(unittest.TestCase):
    def replay(self, addresses, dual=False):
        args = SimpleNamespace(dual_xhci=dual, direct=False, nested=not dual,
                               ethernet=False, dhcp=False, at_boot=False)
        with patch.object(hub, "attach", side_effect=addresses), patch.object(hub, "detach"), \
                patch.object(hub, "input_check"), patch.object(hub, "check_desktop"):
            hub.exercise(args, None, None)

    def test_only_detached_addresses_can_be_reused(self):
        self.replay([1, 2, 3, 4, 3, 4, 1, 2, 3, 4])
        self.replay([1, 2, 3, 4, 1, 3], dual=True)

    def test_nested_hubs_and_children_share_one_address_space(self):
        for index in (2, 4, 8):
            ids = [1, 2, 3, 4, 3, 4, 1, 2, 3, 4]
            ids[index] = 2
            with self.subTest(index=index), self.assertRaisesRegex(RuntimeError, "duplicate device"):
                self.replay(ids)

    def test_reconnected_dock_cannot_shadow_the_other_controller(self):
        for pair in ([2, 3], [1, 4], [1, 1]):
            with self.subTest(pair=pair), self.assertRaisesRegex(RuntimeError, "duplicate device"):
                self.replay([1, 2, 3, 4, *pair], dual=True)


class HubInput(unittest.TestCase):
    REGISTER = b"[USB-HID] registered Keyboard (addr=1, ep=0x81, Xhci)\n"
    REPORT = b"[USB-HID] dev 1 (Keyboard) data: n=8\n"
    REMOVE = b"USB: removed device 1 (port 5, 0627:0001)\n"

    def replay(self, keyboard):
        guest, qmp = Mock(), Mock()
        qmp.command.return_value = [{"name": "QEMU HID Mouse", "current": True}]
        guest.wait.side_effect = [b"", b"[cursor-hb] virt=(0,0)", b""]
        guest.log.read_bytes.return_value = (keyboard
            + b"[USB-HID] registered Mouse (addr=2, ep=0x81, Xhci)\n"
            + b"[USB-HID] dev 2 (Mouse) data: n=4\n")
        hub.input_check(guest, qmp, 1, 2, 1)

    def test_boot_reports_after_registration_survive_login(self):
        self.replay(self.REGISTER + self.REPORT + b"USB: removed device 10 (port 2)\n")
        self.replay(self.REGISTER + self.REPORT + self.REMOVE + self.REGISTER + self.REPORT)

    def test_stale_or_incomplete_keyboard_report(self):
        for log in (self.REGISTER + self.REPORT + self.REMOVE + self.REGISTER,
                    self.REGISTER + self.REPORT + self.REMOVE,
                    self.REGISTER + self.REPORT.replace(b"n=8", b"n=")):
            with self.subTest(log=log), self.assertRaisesRegex(RuntimeError, "Keyboard"):
                self.replay(log)


if __name__ == "__main__":
    unittest.main()
