# SSH

`ssh` opens a shell or runs a program on another computer, `ssh-keygen` creates a key for signing in without a password. anyOS has no SSH server.

```
ssh [-t] [-T] [-p PORT] [-l USER] [-i KEYFILE] [USER@]HOST [COMMAND...]
ssh-keygen [-f FILE] [-C COMMENT] [-N PASSPHRASE]
```

- Keys and known servers are in `~/.ssh`, in the formats of OpenSSH: `id_ed25519`, `id_ed25519.pub`, `known_hosts`. Only the owner can read them.
- The key of a new server has to be confirmed. If the key of a known server has changed, `ssh` refuses to connect.
- `~.` at the start of a line ends the connection.
- The exit code is that of the program on the server, 255 for problems of `ssh` itself.

## Library

`libs/libssh` holds the protocol without any input or output: the caller passes in received bytes with `feed`, sends what is in `output` and handles the events from `next`. The feature `terminal` adds `terminal::Session` for programs on anyOS, which connects, checks the server and asks for passwords.

| | Supported |
|---|---|
| Key exchange | curve25519-sha256, strict |
| Encryption | chacha20-poly1305, aes256-gcm |
| Server keys | Ed25519, ECDSA P-256, RSA with SHA-2 |
| Sign-in | Ed25519 key, password, keyboard-interactive |

`cargo +stable test --target x86_64-unknown-linux-gnu` in `libs/libssh` runs the client against the OpenSSH server of the host, on the loopback address with temporary keys.
