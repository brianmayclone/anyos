#!/bin/bash
# Real Debian executables. No GitHub token or external API call needed.
set -eu
cd /tmp
node --version
node -e 'const fs=require("fs"); fs.writeFileSync("result",String(6*7)); setTimeout(()=>console.log("NODE_OK="+fs.readFileSync("result","utf8")),10)'
gh --version
gh help repo view > gh-help
grep 'gh repo view' gh-help
echo GH_OK
rustc --version
cargo --version
mkdir -p hello/src
cd hello
printf '[package]\nname = "hello"\nversion = "0.1.0"\nedition = "2021"\n' > Cargo.toml
echo 'fn main() { println!("RUST_OK={}", 6 * 7); }' > src/main.rs
cargo run --offline
echo TOOLS_OK
