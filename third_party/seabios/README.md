# SeaBIOS firmware artifact

This directory vendors the SeaBIOS runtime firmware used by ASL's
`seabios-x86_64` boot profile.

- Source package: SeaBIOS
- Packaged source on the development host: Debian `seabios` 1.16.3-2
- Runtime artifact: `seabios.bin`
- Installed anyOS path: `/System/firmware/avm/seabios.bin`
- SHA-256: `1a9ea4f17bcfb27bda5728e2c21d9fa074cf7947b9b4910bb28213a735c96735`

The bundled copyright and license summary from the Debian package is kept in
`COPYRIGHT.debian`.

AVM also uses the standard VGA option ROM for PCI 1234:1111. The file
`vgabios-stdvga.bin` comes from Debian's unmodified [SeaBIOS 1.16.3-2 package](https://deb.debian.org/debian/pool/main/s/seabios/seabios_1.16.3-2_all.deb).
It is installed alongside the system firmware. SHA-256 is
`88277c3ebff60fe83696d99d44b7eee4426112ee1763c87347c30a5b75781932`.
`vgabios-virtio.bin` from the same package belongs to the virtio graphics card
(PCI 1af4:1050). The one of the standard card names a wrong address of the video
memory there. SHA-256 is
`c3096289d6dc1ea4250e063dc664bd2be4e2d493390c353c22877c8472fa6450`.
[Upstream source](https://deb.debian.org/debian/pool/main/s/seabios/seabios_1.16.3.orig.tar.gz)
and [Debian packaging](https://deb.debian.org/debian/pool/main/s/seabios/seabios_1.16.3-2.debian.tar.xz)
are available for the same version.
