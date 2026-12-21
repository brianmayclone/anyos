# LXE installation on demand

Run `python3 tests/compat/lxe_welcome.py build/anyos-uefi.img` against a newly
built UEFI image with no saved login, Debian package cache or installed LXE
base. The test needs QEMU with KVM, OVMF, the standard 1024×768 desktop with
the German keyboard layout and access to Debian mirrors. Use `--ovmf` to
select another firmware file. All guest writes go to a disposable snapshot.

The test selects the stock account with UID 1000 and waits for the compositor
to report that identity. It checks that no LXE prompt has appeared, opens
**LXE Manager** from desktop search, clicks **Install LXE**,
confirms the system action using the disposable image’s default passwordless
admin account, captures the summary and expanded details, checks the package
output through htop and checks that no C development packages were pulled,
clicks **Done**, then opens
Terminal and runs `apt --version` and `htop --version` inside LXE. Keep the
serial log and screenshots in the local output directory under `build`.

Use `--launch-only` for an offline check of login and manual startup.
To test a staged upgrade, pair the current Manager with a compositor from
before a4c4115b0 and add `--legacy-compositor`. This requires the old
startup request to reach the Manager and be ignored before any UI opens.
A manual launch from desktop search must still succeed.

A root-only test misses permission regressions. On the affected build the
downloads succeeded, but the normal account could not create the first
package's documentation directory under `/usr/share/doc`. Native chmod had
interpreted Debian mode 0755 as an anyOS permission mask. Also check that
the case-only alias `pam.7.gz` resolves to the actual `PAM.7.gz` payload on
exFAT. The alias must not replace the file with a self-referencing link.
