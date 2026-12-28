# Nouveau mit einer nicht antwortenden Ada-Modellkarte (#2180)

Am 28. Dezember 2026 startete ein x86-64-Gast mit anyOS 0.6.7900
(Basis `22acbee0c433`) trotz einer nicht antwortenden Modellkarte.
Der Versuch betrifft nur die Fehlerbehandlung für `10DE:27B0`.
Die frühere Probe ohne protokollierte Gastversion bleibt davon getrennt.

## Aufbau

- [Nouveau bauen](../../scripts/build_drm_module.py) mit `--driver nouveau`.
  Der Test verwendete Linux 6.14 (`38fec10eb60d`) und den anyOS-Stand
  `eebdd56035`. SHA-256 des getesteten Moduls
  `dc5146cfede1570406779c1c606f13bb13487ec56af35f0c28d05314fb43f2aa`.
- In einer privaten [Überlagerung](../compat/common_base.py) lagen
  `nouveau.mod` und `nouveau.licences.txt` unter `/System/Drivers/modules`.
  Nur dieser Gast lud das Modul über die Zeile `nouveau` in
  `/System/etc/modules.conf`. Die Datei `/System/etc/linuxkpi-unload`
  enthielt `1` für die Gerätefreigabe nach einer Sekunde.
- QEMU/KVM mit Q35, vier virtuellen CPUs, 3072 MiB gemeinsam nutzbarem
  Gastspeicher und Standard-VGA für das Bild. [dead_card.py](../drivers/dead_card.py)
  simulierte die RTX 4000 SFF Ada über vfio-user an `00:02.0` mit
  `--card 10de:27b0 --value ffffffff`. Alle Register lieferten Einsen.
  QEMU meldete, dass sich die Fehlerbehebung für das Modell nicht aktivieren ließ.

## Beobachtung

| Gastzeit in ms | Ereignis |
| --- | --- |
| 481 | Nouveau fand das PCI-Gerät. |
| 496 | Der Gerätestart scheiterte mit `-19`. Nouveau meldete null Geräte. |
| 553 | Der Kernel meldete den Start des Benutzerraums. |
| 1497 | LinuxKPI meldete die Gerätefreigabe. |
| 1498 | Die Initialisierung des Moduls gab `0` zurück. |

Der Rückgabewert des Moduls belegt keinen erfolgreichen Kartenstart.
Das Modell zählte zwei Registerlesevorgänge und keinen Schreibzugriff.
Die VM wurde nach der Freigabemeldung beendet. Weder Firmwarestart,
Bildausgabe noch Beschleunigung auf einer echten NVIDIA-Karte wurden geprüft.
