# Inheritance request on a temporary file (#3046)

Build both probes with
`bash tests/compat/build-pe-file-inherit.sh inh32.exe inh64.exe`.
Use a fresh offline overlay of the clean image and the standard account
with UID 1000. Place both executables in the root of the Windows drive.
In the guest terminal run

```sh
wxe setup
wxe run /System/var/wxe/drive_c/inh32.exe
wxe run /System/var/wxe/drive_c/inh64.exe
```

Record the Windows process status for each width. Each probe creates its own
directory below the personal temporary directory and creates a file in it.
The probe checks the owner, matching group and four full-access entries,
including the directory inheritance flags. It passes eight zero bytes to
`SetNamedSecurityInfoW` with `DACL_SECURITY_INFORMATION` and
`UNPROTECTED_DACL_SECURITY_INFORMATION`. The zero bytes do not form a
valid ACL. An initialized empty ACL is a separate control.

The probe preserves the primary result (0 or 1336) until it has checked
that the security descriptors are unchanged, that malformed and unsupported
requests fail and that the initialized empty ACL gets access denied.
After deleting the file it requires a missing-file error for the same
request. The temporary directory must also be removed.

| Status | Meaning |
| --- | --- |
| 0 | The primary request succeeded and all controls passed. |
| 1336 | The primary request returned ERROR_INVALID_ACL and all controls passed. |
| 10–12 | The temporary path or creation step failed. |
| 20–26 | The initial descriptors, validation or first readback differed. |
| 30–39 | A comparison request or final readback differed. |
| 40–41 | Cleanup failed. |
| 42–43 | The initialized empty ACL failed validation or did not return access denied. |

Other primary errors are returned directly and can overlap the diagnostic
codes. This test describes WXE on the standard account. A result from
native Windows and an installation of the original application require
separate evidence.
