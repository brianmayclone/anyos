# Network shares in Finder

Press **Ctrl+L**, enter a folder path and press **Enter**. Finder accepts `\\files.example.org\projects\team`, `//files.example.org/projects/team` and `smb://files.example.org/projects/team`. Use a DNS name or IPv4 address. Leave passwords out of the path.

## Choose a connection

- **Connect** opens a private share. Enter the server account name or `DOMAIN\username` and the password. Finder sends the login request directly to the kernel and clears its password field. The client uses NTLMv2 and requires SMB signing. Failed sign-ins stop with an error.
- **Connect as Guest** opens a public, unsigned share visible to all local accounts. Both account fields must be empty. Use this only for public files on a trusted network.

Open the share under **Network** in the sidebar. Use **Unmount** from its context menu when finished. A mount survives closing Finder. Private mounts belong to the local UID. Processes running under that UID can use the share, including after a new login. The remote server controls the file permissions.

## Files and interruptions

Files and folders can be created, changed, shortened, renamed, moved within the share and deleted. An open file keeps its handle on the server, so programs cannot mix up two files. Names with `\ : * ? " < > |` are refused.

- A request waits up to 30 seconds for an answer. A server that does not answer holds up only the programs that use its share, and these can be ended meanwhile.
- After an interruption the next access connects again. For this the kernel keeps the password of a private share in its memory until the share is unmounted. If the server no longer accepts it, the share has to be opened again.
- A file that was being written during an interruption stays incomplete. The program gets an error when it writes the next time or closes the file. A file that was only read is opened again if its size and time have not changed.
- Finder copies and moves in the background. The window shows how much is done and can cancel, an unfinished copy is removed.
- A full server is reported as "no space". An error that comes after part of the data is reported with the next write or when closing.

## DFS and interoperability

When a guest folder cannot be opened or a signed DFS namespace reports a missing link, Finder can request a [DFS referral over IPC$](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-smb2/81da0080-7f42-486e-932d-64f14f24ebcf). Enter the full namespace folder in the address field. Finder preserves the remaining path and prompts for the new destination. For a private namespace, the referral request uses the existing signed session. Finder closes that connection and asks you to sign in separately to the displayed target. It never forwards credentials or offers a guest downgrade on this route. The client offers the first usable storage target, rejects repeated paths and limits redirects to four. Domain discovery and automatic target failover are unavailable.

The client uses TCP port 445 and SMB 2.0.2. Private connections [verify message signatures](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-smb2/5b570c0b-0854-4324-8fb5-d410692dde3e). Signing protects integrity. File contents remain unencrypted on the network. Servers that require SMB3 encryption, a newer dialect or Kerberos-only authentication cannot be opened with this client. Finder does not reuse an anyOS, LDAP, Active Directory or Remote Desktop password.

## Integration test

Run `bash tests/smb_guest.sh` on Linux as a regular user with Samba's `smbd` and `pdbedit`, Python 3, stable Rust and the workspace dependencies available offline. The script starts a temporary server on loopback TCP port 15445. It creates a private Samba database and removes the test files and database on exit. The full share needs `bwrap` and is skipped without it.

The tests use the kernel SMB client with a host TCP adapter. They check directory enumeration, reading and writing, similar names, large files, renaming, a broken connection, a program that ends while it waits, a full share, signed sessions, denial after a simulated UID change, signature integrity, Unicode paths and live guest and signed DFS storage referrals. The test server runs locally and requires no production credentials.
