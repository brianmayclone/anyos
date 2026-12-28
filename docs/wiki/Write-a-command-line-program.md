# Write a command line program

You need a [checkout that builds](Build-anyOS.md). This example makes the command
`hello`.

## 1. Create the files

Copy the small program `yes` and give it a new name:

```sh
mkdir -p bin/hello/src
cp bin/yes/build.rs bin/hello/
sed 's/"yes"/"hello"/' bin/yes/Cargo.toml > bin/hello/Cargo.toml
```

`bin/hello/src/main.rs`:

```rust
#![no_std]
#![no_main]

anyos_std::entry!(main);

fn main() {
    let mut buffer = [0u8; anyos_std::process::ARGS_MAX];
    let name = anyos_std::process::args(&mut buffer).trim();
    if name.is_empty() {
        anyos_std::println!("Hello from anyOS!");
    } else {
        anyos_std::println!("Hello, {}!", name);
    }
}
```

## 2. Register it

Add a line to [`cmake/UserPrograms.cmake`](../../cmake/UserPrograms.cmake), beside the
other programs:

```cmake
add_rust_user_program(hello)
```

## 3. Build and try it

```sh
bash scripts/build.sh --basic
bash scripts/run.sh --kvm --std --snapshot
```

Open **Terminal** in anyOS and try both commands.

| Command | Expected output |
| --- | --- |
| `hello` | `Hello from anyOS!` |
| `hello Anna` | `Hello, Anna!` |

## Reading arguments

[`process::getargs`](../../libs/stdlib/src/process.rs) copies the command line,
including the program name, into your buffer. A smaller buffer can cut off the
end of the command line. Use `process::ARGS_MAX` bytes to leave room for the
whole line.

The example uses `process::args` to skip the program name. It treats the
remaining text as one name, so `hello Anna Maria` prints `Hello, Anna Maria!`.

For separate arguments, use [`args::tokenize`](../../libs/stdlib/src/args.rs).
It keeps quoted words together. For example, `"my file.txt" --verbose` gives
you two arguments, `my file.txt` and `--verbose`, in that order. Use
`anyos_std::args::parse(raw, b"n")` to read short options and positional
arguments. The `n` tells the parser that `-n` takes a value, as in `-n 10`.

## Good to know

- There is no Rust standard library. Use `anyos_std::String`, `anyos_std::Vec`,
  `anyos_std::format!` and the modules `fs`, `net` and `process`.
- Everything in the library: [Standard library](../stdlib-api.md)

Next: [Write a program with a window](Write-a-window-program.md)
