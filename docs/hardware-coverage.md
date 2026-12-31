# Which computers anyOS has basic drivers for

Counted on December 28, 2026 with device lists of real computers, to decide
which driver comes next. A driver that exists is not proof that the device
works, see the [driver list](driver-compatibility.md) for what was tested.

Source: "[Most popular PCI devices](https://github.com/linuxhw/LsPCI)" by the
Linux Hardware Project (linux-hardware.org), licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). anyOS counted the
reports, only shares are shown here. One report
for each model with at least five computers, weighted with their number: 215915
computers, many of them older than 2011. Devices that are not on PCI are
missing, such as the touchpad bus of AMD and of Intel Atom before 2016, and
eMMC that small notebooks only describe in ACPI. Their real share is higher.

SATA (also in RAID mode), NVMe, VMD and the USB controllers are recognized by
their class and are therefore left out.

| Type | Maker | Computers | Ethernet without driver | Touchpad bus without driver | eMMC | Card reader without driver |
|---|---|--:|--:|--:|--:|--:|
| All | all | 215915 | 13.6 % | 1.5 % | 2.1 % | 8.1 % |
| Notebook | all | 121999 | 14.3 % | 2.3 % | 3.2 % | 14.0 % |
| Notebook | HP | 26013 | 6.6 % | 0.3 % | 0.7 % | 25.1 % |
| Notebook | Dell | 22408 | 13.1 % | 0.6 % | 1.0 % | 7.0 % |
| Notebook | Lenovo | 17656 | 3.7 % | 1.4 % | 1.7 % | 5.4 % |
| Notebook | ASUS | 15481 | 13.1 % | 1.9 % | 1.2 % | 14.7 % |
| Notebook | Acer | 12560 | 33.4 % | 1.8 % | 4.2 % | 23.4 % |
| Notebook | Apple | 4660 | 54.9 % | 0.6 % | 0.0 % | 0.0 % |
| Notebook | Samsung Electronics | 3187 | 21.1 % | 0.0 % | 0.5 % | 0.5 % |
| Notebook | Toshiba | 2769 | 23.5 % | 0.0 % | 0.0 % | 19.5 % |
| Notebook | MSI | 1912 | 1.6 % | 0.0 % | 0.0 % | 19.5 % |
| Notebook | Gigabyte | 95 | 0.0 % | 0.0 % | 0.0 % | 6.3 % |
| Notebook | others | 15258 | 13.1 % | 11.8 % | 15.9 % | 12.3 % |
| Desktop | all | 93916 | 12.7 % | 0.5 % | 0.6 % | 0.5 % |
| Desktop | ASUS | 26294 | 9.8 % | 0.1 % | 0.1 % | 0.0 % |
| Desktop | Gigabyte | 17247 | 5.4 % | 0.0 % | 0.1 % | 0.0 % |
| Desktop | MSI | 11700 | 1.4 % | 0.1 % | 0.0 % | 0.0 % |
| Desktop | ASRock | 8623 | 5.9 % | 0.0 % | 0.0 % | 0.0 % |
| Desktop | Dell | 7807 | 25.7 % | 2.6 % | 0.3 % | 1.1 % |
| Desktop | HP | 6797 | 25.6 % | 0.1 % | 0.0 % | 1.0 % |
| Desktop | Apple | 2430 | 100.0 % | 0.0 % | 0.0 % | 0.0 % |
| Desktop | Acer | 1245 | 26.3 % | 0.0 % | 0.0 % | 2.2 % |
| Desktop | Lenovo | 422 | 11.6 % | 0.0 % | 0.0 % | 16.6 % |
| Desktop | Samsung Electronics | 37 | 0.0 % | 0.0 % | 0.0 % | 0.0 % |
| Desktop | others | 11314 | 10.4 % | 2.2 % | 4.6 % | 2.0 % |

"Without driver" means that none of these devices in the computer has a driver
of anyOS. Drivers for Windows are not counted.

## Order

| | Gap | Computers | Effect |
|--:|---|--:|---|
| 1 | eMMC, storage soldered to the board | 2.1 % | Often the only disk of small notebooks, so anyOS cannot be installed there |
| 2 | Touchpad bus of Apollo Lake and Gemini Lake | 1.5 % | Touchpad does nothing in the installer. Mostly the same notebooks as 1 |
| 3 | Realtek card readers other than RTS522A | 8.1 % | Cards cannot be read |
| 4 | NVIDIA nForce, 1.7 %, Intel 82566 and 82567, 1.4 %, older Atheros, 0.8 %, Intel 82578, Broadcom BCM5717 to BCM5720, BCM5761 and BCM5906 | | No wired network, mostly before 2011 |

Intel 82579 (3.6 %), most of Broadcom NetXtreme and NetLink (4.8 % with those
still missing), Atheros AR8131 to AR8152 (2.6 %), Marvell Yukon 2 (1.5 %) and Intel 82577 had been in this
list and have drivers now, which were only checked against models. The table at
the top still counts computers with these adapters as "without driver".

## Sleep

A computer only switches its devices off in sleep if anyOS can bring all of them
back. Otherwise it stays in a lighter sleep in which the devices keep running
and the battery empties sooner. These drivers cannot bring their device back yet:

- USB controllers before USB 3 (EHCI, OHCI and UHCI), so nearly all computers before 2012
- IDE controllers, NVMe behind Intel VMD, and optical drives
- Realtek RTL8139 and AMD PCnet network adapters
- Screens that only show the picture of the firmware

Found by comparing the drivers with the list in
[`suspend.rs`](../kernel/src/drivers/suspend.rs), not by tests on such computers.
