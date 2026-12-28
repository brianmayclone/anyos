"""Build a standalone Rust guest probe against the current anyOS stdlib."""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def build_probe(output, anyelf, source, name, libraries=()):
    more = "".join(f'{lib}={{path="{ROOT / "libs" / lib}"}}\n' for lib in libraries)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        (work / "Cargo.toml").write_text(f'''[workspace]
[package]
name="{name}"
version="0.1.0"
edition="2021"
[dependencies]
anyos_std={{path="{ROOT/'libs/stdlib'}"}}
{more}[[bin]]
name="{name}"
path="{source.resolve()}"
''')
        target = output / "target"
        subprocess.run([
            "cargo", "rustc", "--offline", "--release", "--manifest-path", work / "Cargo.toml",
            "--target-dir", target, "--target", ROOT / "x86_64-anyos-user.json",
            "-Zbuild-std=core,alloc", "-Zbuild-std-features=compiler-builtins-mem",
            "--", f"-Clink-arg=-T{ROOT / 'libs/stdlib/link.ld'}",
        ], check=True, cwd=ROOT)
        binary = output / name
        elf = target / f"x86_64-anyos-user/release/{name}.elf"
        subprocess.run([anyelf, "bin", elf, binary], check=True)
        return binary
