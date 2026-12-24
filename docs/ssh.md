# SSH

`ssh` opens a shell or runs a program on another computer, `ssh-keygen` creates a key for signing in without a password. `scp` and `sftp` copy files. anyOS has no SSH server.

```
ssh [-t] [-T] [-p PORT] [-l USER] [-i KEYFILE] [USER@]HOST [COMMAND...]
scp [-r] [-q] [-P PORT] [-i KEYFILE] SOURCE... TARGET
sftp [-P PORT] [-i KEYFILE] [USER@]HOST[:FOLDER]
ssh-keygen [-f FILE] [-C COMMENT] [-N PASSPHRASE]
```

- Keys and known servers are in `~/.ssh`, in the formats of OpenSSH: `id_ed25519`, `id_ed25519.pub`, `known_hosts`. Only the owner can read them.
- The key of a new server has to be confirmed. If the key of a known server has changed, `ssh` refuses to connect.
- `~.` at the start of a line ends the connection.
- The exit code is that of the program on the server, 255 for problems of `ssh` itself.
- For `scp`, files on the server are written as `[USER@]HOST:PATH`. `*` and `?` work in the last part of the path, also in `sftp`.
- `sftp` reads commands from the terminal or from a file (`sftp HOST < commands`), `help` lists them.
- Copying does not keep dates and rights. Links to folders and names that cannot be used here are left out and reported. The exit code is 1 if something was not copied.

## Library

`libs/libssh` holds the protocol without any input or output: the caller passes in received bytes with `feed`, sends what is in `output` and handles the events from `next`. The feature `terminal` adds `terminal::Session` for programs on anyOS, which connects, checks the server and asks for passwords, and `copy::Copy`, which copies files and folders with a progress display.

`sftp::Sftp` lists, reads and writes files on a server over any connection that implements `sftp::Link`. Reads and writes use several requests at a time.

| | Supported |
|---|---|
| Key exchange | curve25519-sha256, strict |
| Encryption | chacha20-poly1305, aes256-gcm |
| Server keys | Ed25519, ECDSA P-256, RSA with SHA-2 |
| File transfer | SFTP version 3, not the old scp protocol |
| Sign-in | Ed25519 key, password, keyboard-interactive |

`cargo +stable test --target x86_64-unknown-linux-gnu` in `libs/libssh` runs the client against the OpenSSH server of the host, on the loopback address with temporary keys.
