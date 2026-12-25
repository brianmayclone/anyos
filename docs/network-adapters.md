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
- **Tools**: Settings, Network; `ifconfig`; `dhcp eth1` renews one adapter.
  Programs use `net::adapters()` and `net::set_adapter_enabled()`.

Limits: IPv6, forwarding and the DNS server come from the preferred adapter
only. Broadcasts go out there as well. Programs on this computer hear them too,
even without a network. Answers over UDP choose the adapter by
the target, not by the address that was asked.

Verified in a VM with VirtIO and an Intel 82576 (Windows driver) in separate
networks, TCP in both directions, cable pulled, adapter unplugged and switched
off; and with a cable beside a physical RTL8922AE (Windows driver).
