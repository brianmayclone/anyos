# Directory login

The graphical login picker supports provisioned accounts from LDAP and Active Directory over LDAPS. Select the displayed principal name, then enter its directory password. A local account with an email address retains its local authentication method. Keep a separate local administrator account for recovery.

[Settings](#set-up-a-directory-account) · [SYSVOL](#read-a-policy-from-sysvol) · [Manual provisioning](#provision-an-account) · [Sign-in hours](#restrict-sign-in-hours) · [Group Policy import](#import-interactive-logon-rights) · [Policy coverage](#policy-coverage) · [Recovery](#verification-and-recovery)

## Set up a directory account

| Installation assistant | Automatic controller discovery |
|:---:|:---:|
| [![Administrator page of the installer with the option to set up Active Directory or LDAP](../assets/screenshots/anyos-install-administrator.png)](../assets/screenshots/anyos-install-administrator.png) | [![Settings after entering a domain with a trusted enterprise CA](../assets/screenshots/anyos-domain-join.png)](../assets/screenshots/anyos-domain-join.png) |

On a fresh **legacy BIOS** installation, create the local administrator
password and select **Set up Active Directory or LDAP after first sign-in**.
The first root desktop opens the account manager once. You can dismiss it,
connect to the network and continue later. Upgrades skip this step.

On an installed system, sign in as **root** and open **Settings → Profile →
AD / LDAP**. Scroll below the password controls if necessary. Only the local
administrator can manage these accounts. Use a protected administrator
account and retain local access for recovery.

### Join Active Directory

1. Connect to the organization’s network and use its DNS server. Enter the
   DNS domain, for example `lab.test`, and choose **Continue**.
2. Check the discovered controller and computer name. A managed CA verifies
   the server automatically. Without one, confirm the certificate with IT
   over an independent channel before selecting **Trust this server certificate**.
   Discovery sends no password.
3. Enter a username or its principal name and the domain password. Choose
   **Join**. The account needs permission to create a computer in the domain's
   default computer container. anyOS discovers the NetBIOS domain, container,
   user DN and object GUID. It creates a new workstation account, authenticates
   as that computer and reads the applicable policies before enabling login.
   An existing computer account is never overwritten.
4. Sign out and select the account. The same account remains available after
   restart. **Add account** on a joined computer enrolls another user.
   A separate local administrator still manages this list.

The controller validates credentials at sign-in. anyOS checks the user's
immutable object identity, current group SIDs from `tokenGroups`, any assigned
logon hours and the computer's interactive logon rights. A deny takes
precedence. No local group filter is needed. Domain group names do not
grant local administrator privileges. Each account gets a private UID and
home. Login requires connectivity, even when policies are cached.

### Managed deployment

- Provide DNS SRV records for `_ldap._tcp.dc._msdcs.<domain>` or the
  fallback `_ldap._tcp.<domain>` and an IPv4 address for each controller.
  The client selects in-domain LDAP targets, then uses LDAPS on TCP 636.
  Allow signed SMB2 on TCP 445 to the same controller.
- Deploy the trusted issuing CA as a DER certificate at
  `/System/users/directory/ca.der` before enrollment. Use root ownership
  and mode `0xF00` on the directory and file. With this file present, a
  failed certificate chain, name or time check stops discovery. Set the
  system clock first. After enrollment the controller and leaf are pinned.
  Certificate rotation and controller migration need administrator planning.
- Use the computer hostname or let the wizard generate a unique name.
  User principal names currently require the same DNS suffix, ASCII and
  at most 31 bytes. Use a user with a populated userPrincipalName.
- The [computer password](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-adts/6e803168-f140-4d23-b2d3-c3a8ab5917d2)
  is randomly generated. Treat the root-only `machine.conf` and any
  `machine.pending` as secrets. Do not copy enrolled machines into images.
  A pending join can resume by checking the saved machine identity.
  Resolve ambiguous server failures with the domain administrator before
  reusing a computer name. The joining user's password is never persisted.

### Automatic computer policy

At enrollment, at startup and every 90–120 minutes, anyOS evaluates domain
and OU links, link order, blocked inheritance, enforced links, computer
flags, and the computer's Read and Apply permissions. After checking version
numbers in AD and SYSVOL it merges the supported assignments from
`GptTmpl.inf` in precedence order. Choose **Sync policies** for an immediate
refresh. See [service health and retries](services.md#domain-policy-refresh).

The supported assignments are `SeInteractiveLogonRight` and
`SeDenyInteractiveLogonRight`. An explicit empty allow list denies everyone.
An omitted right retains its last assignment on existing profiles. Failed
or ambiguous refreshes keep the last applied rights. Review stale policies
after a failed refresh. The service updates matching active profiles in
one batch. Changes apply at the next login. It does not terminate sessions.
Site links, WMI filters, cross-forest policies and general Windows client
extensions are outside this scope. Unsupported filters can block refresh.

### Advanced LDAP and manual profiles

Choose **Advanced** for standalone LDAP, manual profiles or maintenance.

1. Choose **Add account**. Use **Import profile** with a trusted, password-free
   configuration from your administrator, or enter the fields manually.
   The [profile format](#provision-an-account) explains the certificate
   fingerprint, object identifier and directory names. Verify the proposed
   NetBIOS domain. A DNS suffix does not always match the short domain name.
2. Select **Check sign-in hours** only for an AD account with an assigned
   schedule. Optionally [read a policy from SYSVOL](#read-a-policy-from-sysvol).
3. Choose **Save**. The kernel assigns a private user ID and home directory
   and protects the profile. Saving validates the local record. Online
   authentication happens at sign-in.
4. Sign out, select the account and enter the directory password. If the
   previous account is preselected, use the back arrow to show all accounts.
   The controller must be reachable over LDAPS.

Select an existing profile to change its server, certificate pin, user DN,
required group or policy. The provider, principal, object identifier and
NetBIOS domain stay bound to the identity. **Disable** requires confirmation
and prevents future sign-ins. **Reactivate** keeps the original UID and home.
An active desktop remains open until sign-out. Manual enrollment alone does
not join the computer.

## Read a policy from SYSVOL

Under **Advanced**, open **Group Policy** from an AD profile. Check the server shown at the
top. Enter the DNS domain, the GUID of one applicable computer GPO and
a separate account with read access to SYSVOL. Confirm the trusted source,
then choose **Read SYSVOL**. Return to the account and choose **Save**
to apply the imported console rights. Review the [supported settings](#import-interactive-logon-rights)
before replacing an existing policy.

The client connects to that server's SYSVOL share using signed SMB2 with
NTLMv2 on TCP 445. SMB traffic is signed but unencrypted. Use a trusted
network. There is no guest fallback or automatic referral. The password
is used for this request only. The reader checks the version in `GPT.INI`
before and after reading
`Machine/Microsoft/Windows NT/SecEdit/GptTmpl.inf` under the selected
policy. A version change or an unsupported principal in a console assignment
aborts the import. The result shows the template version and assignment
counts. Zero means an explicit empty list. A dash means the right is absent.

This is a manual snapshot of one policy. Select the effective policy with
the domain administrator. On a standalone device repeat the read and save operation to refresh the rights. A joined device can replace this snapshot at its next automatic refresh.
Use the [offline importer](#prepare-a-deployment) for a merged export.

## Provision an account

For offline image provisioning, use an administrator-controlled image or maintenance environment. Keep the existing local accounts in `/System/users/passwd`. Allocate a new UID from 1000 through 65534 and use the same free number as the primary GID. Never reuse IDs or home directories. The current kernel account table holds 16 users in total.

1. Create a private home at `/Users/alice@lab.test`, owned by that UID and GID with native mode `0xF00`. The user principal name may contain at most 31 ASCII bytes. Use letters, digits, dot, underscore and hyphen with a single domain separator.
2. Place one UTF-8 line in `/System/users/directory/1201.conf`, replacing 1201 with the chosen UID. Use root ownership and native mode `0x100`. Protect the parent directories and password database against non-administrator writes. Do not include passwords.
3. Obtain the TLS leaf certificate from the directory administrator through a trusted channel. Replace PIN with its 64 hexadecimal SHA-256 digits over DER. Replace UUID with the LDAP entryUUID. For AD use the raw 16-byte objectGUID attribute in wire byte order encoded as 32 hexadecimal digits. Configure the exact login DN and a required direct group membership.

```text
ldap|dc.lab.test|PIN|alice@lab.test|uid=alice,dc=lab,dc=test|UUID|cn=allowed,dc=lab,dc=test
```

For an AD account the line can include a legacy direct group requirement.
The wizard uses `@tokenGroups` in the final field instead. Leave the AD group
field empty in **Advanced** to use the current AD security token. Plain
LDAP profiles still require a group DN.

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

## Import interactive logon rights

An administrator can import two settings from an effective Windows security
template into an AD login profile. They apply at the anyOS graphical login
screen to that provisioned account. Apply the same effective template to
every AD profile that should be in scope. Local accounts and the RDP server
have separate access controls.

| Windows setting | Effect at sign-in |
|---|---|
| [Allow log on locally](https://learn.microsoft.com/en-us/windows/security/threat-protection/security-policy-settings/allow-log-on-locally) · `SeInteractiveLogonRight` | If present, the user or a group must match. An empty assignment allows nobody. |
| [Deny log on locally](https://learn.microsoft.com/en-us/windows/security/threat-protection/security-policy-settings/deny-log-on-locally) · `SeDenyInteractiveLogonRight` | A matching user or group always blocks sign-in, even when explicitly allowed. An empty assignment denies nobody through this setting. |

Every enabled check must pass, including the original account ID, direct
membership and optional time checks. The login process reads the user's
`objectSid` and [tokenGroups](https://learn.microsoft.com/en-us/windows/win32/adschema/a-tokengroups)
through the same pinned LDAPS connection. This allows group SIDs returned
by AD, including transitive membership. The original profile group still
requires direct membership. The controller must be able to compute the
group list. An unavailable, malformed or ranged response, more than 512
group values or an LDAP message above 16 KiB blocks the login.

### Prepare a deployment

1. Have the domain administrator select the effective computer policy for
   this device in **Computer Configuration → Windows Settings → Security
   Settings → Local Policies → User Rights Assignment**. Use a trusted
   export after policy precedence and filtering have been resolved. An
   individual GPO's `GptTmpl.inf` is suitable only when it represents the
   effective assignments. anyOS does not evaluate links, inheritance,
   WMI filters or conflicting GPOs.
   On a Windows reference machine with the intended policy scope, an
   administrator can use [secedit /export](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/secedit-export)
   in an elevated command prompt. The merged export includes local rights.
   Review them before deploying anything to another system.

   ```bat
   secedit /export /mergedpolicy /cfg effective.inf /areas USER_RIGHTS
   ```

2. Keep the original account profile, optionally with `|logonHours`, in
   your protected deployment workspace. Prepare a UTF-8 or BOM-marked
   UTF-16 template. The following SIDs are placeholders for a domain group
   allowed to sign in and a domain group excluded from access.

```ini
[Privilege Rights]
SeInteractiveLogonRight = *S-1-5-21-111-222-333-1100
SeDenyInteractiveLogonRight = *S-1-5-21-111-222-333-1101
```

3. Run this command from the repository root on the administration host.

```sh
python3 scripts/directory_policy.py alice.base.conf effective.inf alice.managed.conf
```

4. Review the resulting profile. The tool writes a new file and prints
   the digest for the password database. Install it as `1201.conf` in the
   example above. Apply ownership and modes again. Update the digest and
   profile together in maintenance mode. Reboot and test using a permitted
   user and an excluded user. Retain the local recovery account.

The importer accepts explicit domain user and group SIDs and three
[well-known identities](https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/understand-security-identifiers).
Everyone (`S-1-1-0`), Interactive (`S-1-5-4`) and Authenticated Users
(`S-1-5-11`) all match an authenticated AD user at the graphical console.
Putting any of these in the deny list blocks every AD login using that profile.
The importer rejects unresolved names, Windows-local BUILTIN groups, duplicate
assignments and oversized output. It cannot infer whether a machine-local
SID belongs to the domain. Check each SID against the intended AD object.
Unrelated settings are ignored. Missing rights add no restriction. Import
a complete effective export from the base profile on each change to
avoid dropping a previous restriction. Treat the export as administrator
input and protect its provenance. Joined computers use [automatic policy refresh](#automatic-computer-policy). There is no offline login cache. Membership is read again at each
new login. Existing sessions are unaffected.

## Policy coverage

| Control | Current behavior | Integration still required |
|---|---|---|
| Interactive logon rights | Automatic computer policy or manual import, checked online | Site and cross-forest policy |
| Sign-in hours and direct group membership | Directory attributes checked online | Active session revocation |
| Domain password and lockout rules | The directory decides whether a bind succeeds | Password changes and expiration prompts in anyOS |
| SMB client signing | Required for private [Finder connections](smb.md) | Machine policy controlling guest access and encryption |
| Remote Desktop | The [server](rdp.md) has its own local user list | AD remote-interactive rights and server-side NLA |
| Inactivity lock, removable storage and application restrictions | No GPO enforcement | Session lock, kernel access checks and application launch controls across all runtimes |

## Verification and recovery

- **No desktop after login**. Confirm that the controller is reachable on
  TCP 636 and the deployed certificate matches the pinned leaf. Check the
  exact DN, object ID, direct membership and account status on the controller.
  Avoid repeated retries against an account subject to lockout.
- **A policy change blocks sign-in**. Check the permitted UTC hour and both
  SID lists. Verify that the controller can return the complete tokenGroups
  attribute. Review the exported assignments with the domain administrator.
- **Failure before contacting the directory**. Check for duplicate IDs and
  home paths, symlinks, file permissions and a digest mismatch. A final
  newline changes the digest. The maximum profile length is 4096 bytes.
- **Recovery**. Use the separate local administrator in maintenance mode.
  Restore the previous protected profile and its matching password database
  record together. Never substitute a local password for an AD identity.

## Tests and boundaries



The kernel rejects local password checks and local password changes on directory records. The root login process retrieves only a matching, bounded profile. It checks the pinned TLS connection on port 636 before attempting a [simple LDAP bind](https://www.rfc-editor.org/rfc/rfc4513.html). A [base-object search](https://www.rfc-editor.org/rfc/rfc4511.html) checks the immutable object identifier and direct memberOf value. A missing group, inaccessible attribute, referral, server error or offline controller denies access. The server must support memberOf and permit the user to evaluate this filter. The profile membership filter requires a direct match.

WXE exposes the effective account through GetUserNameW and both SAM-compatible and principal-name forms of GetUserNameExW. Passwords and login tickets are not forwarded to Windows programs. Windows Netlogon secure channels, automatic machine password rotation, Kerberos SSO, Windows filesystem SID mapping, full GPO processing and live revocation of active sessions are outside this implementation.

Run `bash tests/directory_login.sh` on a Linux host with Clang, stable Rust, OpenSSL, slapd with MDB and memberOf, LDAP utilities and the built BearSSL archive. The test starts an isolated loopback directory, checks login and denial cases, and exercises WXE name formatting.

Run `python3 tests/directory_policy.py` for offline importer checks.
Run `bash tests/directory_ad.sh` on a disposable Linux host with Samba AD DC,
its Python bindings and provisioning data, OpenSSL, iproute2, stable Rust,
the built BearSSL archive and support for unprivileged user, network and
mount namespaces. The isolated test starts an LDAP-only Samba AD controller
on loopback and checks missing, open and closed schedules, user and group
allows, deny precedence and an empty allow list. The test uses synthetic
accounts. A Microsoft Windows domain controller remains a separate validation target.

On the shared x86-64 test disk at `06f15fd3c489` with the updated kernel
and desktop components, Settings imported a synthetic profile, the machine
rebooted and an online Samba AD login opened the assigned desktop. A
separate signed Samba SYSVOL test matched the offline import and rejected
an unsupported assignment and a mid-read version change. The firmware
test used a prepared first-login request on a UEFI overlay. A complete
legacy BIOS install with the new option remains unverified.


Run `bash tests/directory_ad.sh --join` for account creation, duplicate
rejection and machine authentication. The integrated guest test on
`06f15fd3c489` with updated components used a private DNS fixture, a
Samba AD controller and its signed SYSVOL. A managed CA allowed enrollment
without manual trust. After reboot, sign-in opened a private desktop.
A server-side deny for the user's group blocked the next sign-in after
boot refresh. Removing the deny restored access on the following boot.
