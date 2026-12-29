# Updates

Save your work and back up important files first.

## In Settings

1. Sign in. During the installation anyOS asks for the password of an administrator.
2. Open **Settings → Software Update** and choose **Check for Updates**.
3. Choose **Install all**. Do not switch the computer off.
4. Restart when anyOS asks for it. Drivers work without a restart.

![The page for updates in Settings](../../assets/screenshots/anyos-software-update.png)

Your files, accounts, settings and added drivers stay. The page also lists drivers
for your devices.

## In Terminal

```sh
sysupdate check
sysupdate install NUMBER
```

The first command prints the newest version. In the second one, write its number instead of
`NUMBER`, without the "v". It needs root. Then restart.

## Programs

- **Android** programs update themselves. You can turn that off in
  **Settings → Software Update**. In the published versions of anyOS, they
  [cannot be installed yet](../axe/README.md#published-versions).
- **App Store → Updates** lists new versions of native, Android and macOS programs.
- **Linux** programs are not updated there yet.

## Older versions

- **0.4.1426 and older** cannot update themselves. Start the
  [installer](Install-anyOS.md) and choose **Upgrade anyOS**.
- **Coming from 0.4?** Read the
  [notes of 0.5.5768](https://github.com/brianmayclone/anyos/releases/tag/v0.5.5768) first.

## If something goes wrong

See [Troubleshooting](Troubleshooting.md#after-an-update). How updates are signed and
checked: [System updates](../system-updates.md).
