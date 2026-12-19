# Network shares in Finder

Press **Ctrl+L**, enter a folder path and press **Enter**. Finder accepts `\\files.example.org\projects\team`, `//files.example.org/projects/team` and `smb://files.example.org/projects/team`. Use a DNS name or IPv4 address. Leave passwords out of the path.

## Choose a connection

- **Connect** opens a private share. Enter the server account name or `DOMAIN\username` and the password. Finder sends the login request directly to the kernel and clears its password field. The client uses NTLMv2 and requires SMB signing. Failed sign-ins stop with an error.
- **Connect as Guest** opens a public, unsigned share visible to all local accounts. Both account fields must be empty. Use this only for public files on a trusted network.

Open the share under **Network** in the sidebar. Use **Unmount** from its context menu when finished. A mount survives closing Finder. Private mounts belong to the local UID. Processes running under that UID can use the share, including after a new login. The remote server controls the file permissions.

## DFS and interoperability

When a guest folder cannot be opened or a signed DFS namespace reports a missing link, Finder can request a [DFS referral over IPC$](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-smb2/81da0080-7f42-486e-932d-64f14f24ebcf). Enter the full namespace folder in the address field. Finder preserves the remaining path and prompts for the new destination. For a private namespace, the referral request uses the existing signed session. Finder closes that connection and asks you to sign in separately to the displayed target. It never forwards credentials or offers a guest downgrade on this route. The client offers the first usable storage target, rejects repeated paths and limits redirects to four. Domain discovery and automatic target failover are unavailable.

The client uses TCP port 445 and SMB 2.0.2. Private connections [verify message signatures](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-smb2/5b570c0b-0854-4324-8fb5-d410692dde3e). Signing protects integrity. File contents remain unencrypted on the network. Servers that require SMB3 encryption, a newer dialect or Kerberos-only authentication cannot be opened with this client. Finder does not reuse an anyOS, LDAP, Active Directory or Remote Desktop password.

## Integration test

Run `bash tests/smb_guest.sh` on Linux as a regular user with Samba's `smbd` and `pdbedit`, Python 3, stable Rust and the workspace dependencies available offline. The script starts a temporary server on loopback TCP port 15445. It creates a private Samba database and removes the test files and database on exit.

The tests use the kernel SMB client with a host TCP adapter. They check directory enumeration, file reads, signed sessions, denial after a simulated UID change, signature integrity, Unicode paths and live guest and signed DFS storage referrals. The test server runs locally and requires no production credentials.
