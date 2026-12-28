# SPDX-License-Identifier: MIT
"""The routes of the system DLLs as one text, like `routes.rs` puts them together."""


def table(src):
    lines = []
    for folder in ("dll", "ui"):
        for file in sorted((src / "routes" / folder).glob("*.txt")):
            dll = file.name.removesuffix(".txt")
            lines += [f"{dll}!{line}" for line in file.read_text().splitlines() if line and not line.startswith("#")]
    return "\n".join(lines) + "\n"
