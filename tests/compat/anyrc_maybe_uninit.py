"""Run itoa from crates.io and run a MaybeUninit byte-layout probe on anyOS."""
from pathlib import Path

from common_base import ROOT, overlay
from linux_gui import boot, parser


LAYOUT = """
use core::mem::MaybeUninit;

fn main() {
    let a = [MaybeUninit::<u8>::uninit(); 5];
    let p = &a[0] as *const MaybeUninit<u8> as usize;
    let q = &a[1] as *const MaybeUninit<u8> as usize;
    if core::mem::size_of::<MaybeUninit<u8>>() == 1
        && core::mem::size_of::<[MaybeUninit<u8>; 5]>() == 5
        && q - p == 1 {
        let ok: [u8; 3] = [79, 75, 10];
        anyos_std::fs::write(1, &ok, 3);
    }
}
"""


DECIMAL = """
fn show(n: i32) {
    let mut buffer = itoa::Buffer::new();
    let text = buffer.format(n);
    let newline: [u8; 1] = [10];
    anyos_std::fs::write(1, text.as_bytes().as_ptr(), text.len());
    anyos_std::fs::write(1, &newline, 1);
}

fn main() {
    show(-12345);
    show(0);
    show(i32::MIN);
}
"""


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "current")
    cli.add_argument("--ccargo", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    disk = args.output / "test.qcow2"
    binary = args.ccargo or args.build / "sysroot/System/bin/ccargo"
    files = [(binary.resolve(strict=True), "/System/bin/ccargo")]
    for name, deps, source in [
        ("layout", "", LAYOUT),
        ("t", 'itoa = "=1.0.19"', DECIMAL),
    ]:
        manifest = (f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n'
                    f'[dependencies]\n{deps}\n')
        for path, contents in [("Cargo.toml", manifest), ("src/main.rs", source)]:
            fixture = args.output / name / path
            fixture.parent.mkdir(exist_ok=True, parents=True)
            fixture.write_text(contents)
            files.append((fixture, f"/{name}/{path}"))

    overlay(args.base.resolve(strict=True), disk, files)
    with boot(args, disk, fresh=True, online=True, cpus=2) as guest:
        guest.command("cd /t && acargo fetch")
        out = guest.command("cd /t && acargo build")
        assert b"Compiling itoa v1.0.19" in out and b"Finished" in out, out[-1500:]
        out = guest.command("cd /t && acargo run --format elf")
        lines = out.splitlines()
        for value in (b"-12345", b"0", b"-2147483648"):
            assert value in lines, (value, out[-1500:])
        print("PASS itoa 1.0.19 signed decimal output")
        out = guest.command("cd /layout && acargo run --format elf")
        assert b"OK" in out.splitlines(), out[-1500:]
        print("PASS byte size, array size and stride")


if __name__ == "__main__":
    main()
