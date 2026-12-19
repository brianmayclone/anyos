# Directory login

The graphical login picker supports provisioned accounts from LDAP and Active Directory over LDAPS. Select the displayed principal name, then enter its directory password. A local account with an email address retains its local authentication method. Keep a separate local administrator account for recovery.

## Provision a test account

Use an administrator-controlled image or maintenance environment. Keep the existing local accounts in `/System/users/passwd`. Allocate a new UID from 1000 through 65534 and use the same free number as the primary GID. Never reuse IDs or home directories. The current kernel account table holds 16 users in total.

1. Create a private home at `/Users/alice@lab.test`, owned by that UID and GID with native mode `0xF00`. The user principal name may contain at most 31 ASCII bytes. Use letters, digits, dot, underscore and hyphen with a single domain separator.
2. Place one UTF-8 line in `/System/users/directory/1201.conf`, replacing 1201 with the chosen UID. Use root ownership and native mode `0x100`. Protect the parent directories and password database against non-administrator writes. Do not include passwords.
3. Obtain the TLS leaf certificate from the directory administrator through a trusted channel. Replace PIN with its 64 hexadecimal SHA-256 digits over DER. Replace UUID with the LDAP entryUUID. For AD use the raw 16-byte objectGUID attribute in wire byte order encoded as 32 hexadecimal digits. Configure the exact login DN and a required direct group membership.

```text
ldap|dc.lab.test|PIN|alice@lab.test|uid=alice,dc=lab,dc=test|UUID|cn=allowed,dc=lab,dc=test
```

For an AD account the line has this form.

```text
ad|dc.lab.test|PIN|alice@lab.test|CN=Alice,OU=People,DC=lab,DC=test|GUID|CN=Allowed,OU=Groups,DC=lab,DC=test
```

4. Add a record to the existing password database using the uppercase NetBIOS domain and lowercase SHA-256 hex digest of the complete profile file, including its final newline if present. Replace DIGEST and all example identifiers before rebooting.

```text
alice@lab.test:!directory$LAB$DIGEST:1201:1201:Alice:/Users/alice@lab.test
```

5. Reboot and select the account. Repeat the profile and digest update together when rotating a certificate, moving the LDAP object or changing group policy.

## Restrict sign-in hours

AD profiles can require the [logonHours](https://learn.microsoft.com/en-us/windows/win32/adschema/a-logonhours) attribute. Append `|logonHours` immediately after the group DN and update the profile digest. The policy is disabled by default. When enabled, login requires exactly one 21-byte schedule and uses the same pinned domain controller's RootDSE currentTime in UTC. The [weekly bitmap](https://learn.microsoft.com/en-us/windows/win32/api/lmaccess/ns-lmaccess-user_info_2) starts at midnight Sunday. A missing schedule, invalid time or closed time slot denies the sign-in. Existing sessions remain active.

## Scope

The kernel rejects local password checks and local password changes on directory records. The root login process retrieves only a matching, bounded profile. It checks the pinned TLS connection on port 636 before attempting a [simple LDAP bind](https://www.rfc-editor.org/rfc/rfc4513.html). A [base-object search](https://www.rfc-editor.org/rfc/rfc4511.html) checks the immutable object identifier and direct memberOf value. A missing group, inaccessible attribute, referral, server error or offline controller denies access. The server must support memberOf and permit the user to evaluate this filter. Nested group expansion and offline sign-in are unavailable.

WXE exposes the effective account through GetUserNameW and both SAM-compatible and principal-name forms of GetUserNameExW. Passwords and login tickets are not forwarded to Windows programs. Machine domain join, Kerberos SSO, Windows SID mapping, full GPO import and live revocation of active sessions are outside this implementation.

Run `bash tests/directory_login.sh` on a Linux host with Clang, stable Rust, OpenSSL, slapd with MDB and memberOf, LDAP utilities and the built BearSSL archive. The test starts an isolated loopback directory, checks login and denial cases, and exercises WXE name formatting.
