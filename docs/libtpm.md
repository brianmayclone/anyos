# libtpm: a security chip in software

`libs/libtpm` is a TPM 2.0 for virtual machines, written in Rust without an
operating system. AVM uses it for machines with the option "Secure Boot and
security chip". It follows the TPM 2.0 Library Specification of the Trusted
Computing Group.

```rust
let (mut tpm, restored) = libtpm::Tpm::new(saved_state, entropy);
let answer = tpm.execute(command, locality, milliseconds);
if let Some(state) = tpm.changes() { /* write it to a file */ }
```

`entropy` has to fill a buffer with bytes that nobody can guess. The state holds
the secrets of the chip in the clear: whoever can read the file can read what
the chip protects.

## Structure

| Module | Content |
|---|---|
| `tpm` | One command from its bytes to its answer, authorization |
| `commands` | The table of all commands, one module for each area |
| `session` | Sessions, their proofs and hidden parameters |
| `object`, `public`, `keys` | Keys and sealed data, RSA and elliptic curves |
| `nv` | Places for data |
| `pcr` | Registers for measurements |
| `state` | What survives switching off |
| `crypto`, `wire`, `codes` | Hashes and encryption, byte format, numbers |

## What it can do

- RSA with 2048 and 3072 bits, the curves P-256 and P-384, AES in CFB mode,
  SHA-1, SHA-256, SHA-384 and SHA-512
- Registers in banks for SHA-1, SHA-256 and SHA-384
- Primary, ordinary, imported and persistent objects, sealed data
- Sessions with HMAC and policies, protection against guessing
- Quotes and other signed statements

## What is missing

- Sessions that record commands (audit), and hiding parameters with XOR
- Certificates of a maker. The endorsement key is unknown to every service that
  checks for the chip of a certain vendor.
- ECDAA, SM2 and other algorithms that Linux and Windows do not need
- The same protection against attacks by measuring time as in real chips

## Tests

`cargo test -p libtpm --lib` for the target of the host. The tests in
`src/tests.rs` play the part of a guest: they calculate the proofs of sessions
themselves and send thousands of damaged commands.

Debian 13 in AVM recognized the chip as `2.0 TPM`. With `tpm2-tools`, the self-test,
the event log against the registers, a signed quote, sealing to registers,
RSA and ECC signatures (checked by OpenSSL), storage and a persistent key
worked on 25 December 2026. Storage and key survived a restart.
