# Several network adapters

All wired adapters and the radio work at the same time. Each has its own
address, neighbours and switch in the network menu.

- **Names**: wired adapters are `eth0`, `eth1` and so on in the order in which
  they appeared, the radio is `wlan0`. An adapter keeps its name while others
  come and go. `/System/etc/network/interfaces` holds the settings by name.
  An adapter without an entry uses DHCP.
- **Way of a packet** (`kernel/src/net/links.rs`): an answer leaves through the
  adapter whose address was asked. Otherwise the adapter in the network of the
  target sends, with the narrowest network first, and the preferred adapter
  sends everything else.
- **Preferred adapter**: one with a link, an address and a router. A cable comes
  before the radio. When it is unplugged, loses its link or is switched off,
  another one takes over with the address it already has, within about two
  seconds.
- **Addresses from DHCP** end after a time that the server names. `networkd`
  renews them after half of it, first at the same server, later at any. Open
  connections stay. An address that ended or that the server refuses is removed
  at once, and a new one is requested. Fixed addresses are left alone.
- **Tools**: Settings, Network; `ifconfig`; `dhcp eth1` renews one adapter.
  Programs use `net::adapters()` and `net::set_adapter_enabled()`.

Limits: IPv6, forwarding and the DNS server come from the preferred adapter
only. Broadcasts go out there as well. Programs on this computer hear them too,
even without a network. Answers over UDP choose the adapter by
the target, not by the address that was asked.

Verified in a VM with VirtIO and an Intel 82576 (Windows driver) in separate
networks, TCP in both directions, cable pulled, adapter unplugged and switched
off; and with a cable beside a physical RTL8922AE (Windows driver).

## When the network stopped

`ifconfig --health` waits three seconds and shows what still moves in that
time. The output fits on one picture and has no addresses, hardware addresses
or names of networks. How to read it:

| What it shows | What it means |
|---|---|
| `interrupts` stands still, `unread` above 0 | The chip has frames, but its interrupt does not arrive |
| `interrupts` and `received` stand still, `unread` 0 | The chip receives nothing: power saving, cable or a chip that hangs |
| `received` grows, the router does not answer | Frames arrive, but our own do not get out, or the address is no longer valid |
| `unsent` grows | The chip does not send any more |
| `busy yes` with `waiting` growing | A program stopped in the middle of the delivery |
| `taken back` above 0 | That happened, and the reception went on by itself |

The native Realtek RTL8168 and RTL8125 driver families and the Windows NDIS
bridge report interrupts and queue lengths. Only those native Realtek drivers
report the three registers for state, allowed events and command. The RTL8139C+
driver does not report chip counters.
