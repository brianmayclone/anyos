# Installing Visual Studio Code, Claude Desktop and ChatGPT in LXE

## Install from the App Store

Open **Discover** and choose **Get** for Visual Studio Code. If LXE is missing, choose **Install LXE and app**. A standard account needs administrator approval for the Linux environment and again for the application. The Store shows progress at the bottom of the window. Choose **Details** for package output.

Choose **Open** on the featured card or in the app list. On first launch you can choose **Continue without Signing In** in VS Code.

[![Visual Studio Code ready to open from the featured card and the app list](../../assets/screenshots/anyos-store-vscode-installed.png)](../../assets/screenshots/anyos-store-vscode-installed.png)

## Install from Terminal

The Store and Terminal use the same installer. On x86-64 with LXE installed, run the command for your application.

```text
lxe desktop-install code
lxe desktop-install claude-desktop
lxe desktop-install claude-code
lxe desktop-install chatgpt
```

LXE fetches the pinned amd64 package over HTTPS, verifies its exact length and SHA-256, and installs Debian dependencies. LXE itself unpacks the verified payload piece by piece, so one approval covers the whole installation and other Linux programs get no access to the shared files. The installations skip vendor maintainer scripts and leave the configured APT sources alone. No vendor binaries ship with anyOS. A version change requires a new reviewed pin.

The package of Claude Code has no icon, and Microsoft Teams (Web) is a shortcut without a package. For both, the installer fetches the icon that the vendor publishes, checks its size and SHA-256 and keeps it in `/usr/share/pixmaps` of the Linux environment. Without a network the installation goes on and Finder shows a general icon. Removing Claude Code deletes its icon too. Address and SHA-256 are in `libs/liblxecore/src/vendor_icon.rs` and `apps/store/vendor-icons.tsv`.

The resulting applications appear in Finder under **Applications** alongside native apps. The launcher uses the Linux desktop entry and starts as a non-root Linux user. No sandbox-disabling flags are added.

A local download also works. Use the matching file from the table and pass its anyOS path as the final argument. The same verification applies. LXE still needs network access for uncached Debian dependencies. Leave space for the archive, its staging copy, the installed files and Debian packages.

```text
lxe desktop-install code /Downloads/code.deb
lxe desktop-install claude-desktop /Downloads/claude-desktop.deb
lxe desktop-install claude-code /Downloads/claude-code.deb
lxe desktop-install chatgpt /Downloads/chatgpt.deb
```

| Original package | Archive | Application files | Finder bundle |
| --- | ---: | ---: | --- |
| [Visual Studio Code 1.151.0](https://update.code.visualstudio.com/1.151.0/linux-deb-x64/stable) | 251 MiB | 956 MiB | `Visual Studio Code.app` |
| [Claude 19.28495.1](https://downloads.claude.ai/claude-desktop/apt/stable/pool/main/c/claude-desktop/claude-desktop_19.28495.1_amd64.deb) | 191 MiB | 679 MiB | `Claude.app` |
| [Claude Code 2.1.352](https://downloads.claude.ai/claude-code/apt/stable/pool/main/c/claude-code/claude-code_2.1.352-1_amd64.deb) | 157 MiB | 305 MiB | `Claude Code.app` |
| [ChatGPT 26.1212.42035](https://persistent.oaistatic.com/codex-app-prod/linux/deb/pool/main/c/chatgpt/chatgpt_26.1212.42035_amd64.deb) | 510 MiB | 1,574 MiB | `ChatGPT.app` |

## Update and remove

The Store lists an application under **Updates** when anyOS knows another reviewed version than the installed one. **Update** installs it and deletes files that only the old version had.

**Remove** on the page of an application, or `lxe desktop-remove claude-code` in Terminal, deletes the files of the package and its entry in **Applications**. An administrator has to approve it. Close the application first. A program that is still open keeps running until you close it. These stay on the disk:

- settings, sign-ins and documents in the home folders
- Debian packages that were installed with it, because other programs can use them
- files that another package lists as well

If removing stops halfway, repeat it. For Debian packages, see [Remove packages](cli.md#remove-packages).

## Compatibility

**Visual Studio Code** is available in Discover under Development. The [online Store test](https://github.com/brianmayclone/anyos/issues/700) installed LXE and the Microsoft package under a standard account on a fresh 6 GiB guest disk. A separate test used a local copy of the same archive. Finder received the `com.microsoft.VSCode.desktop` launcher and a 128-pixel icon from the package. The original `code --version` CLI reported 1.151.0 x64 as a non-root Linux user and exited successfully.

The registered desktop entry starts Electron with [private network and PID namespaces](https://github.com/brianmayclone/anyos/issues/648) for its sandboxed child. In the guest, `lxe desktop-run com.microsoft.VSCode.desktop` opened the workbench. **Ctrl+N** created a text editor, **Ctrl+S** opened the Save As dialog and the file was written to the Linux home directory.

After the [memory reservation fix](https://github.com/brianmayclone/anyos/issues/682), the shell helper exited successfully and the editor opened under a standard anyOS account without the earlier timeout. We saved a Python file, closed its tab with **Ctrl+W** and reopened it with **Ctrl+O**. The text and Python syntax highlighting were preserved.

To move the window, drag the VS Code logo at the left of the title bar.
The right-hand controls maximize, restore and close the editor. In a
[standard-account test](https://github.com/brianmayclone/anyos/issues/1070),
we opened and closed the editor twice with the same profile. Both launches
returned to the shell after clicking **X**. Process checks after each exit
found no remaining editor or launcher processes.

At 1024 × 768 the [GTK file chooser](https://github.com/brianmayclone/anyos/issues/689) keeps **Save**, **Open** and **Cancel** above the Dock. All three actions were tested with the mouse. Startup can still be slow. Extensions and the integrated terminal have not been verified. Follow [issue #639](https://github.com/brianmayclone/anyos/issues/639) for current test results.

[Anthropic includes Debian 12](https://support.claude.com/en/articles/10065433-install-claude-desktop) in its supported Linux versions. [OpenAI lists Debian 13](https://help.openai.com/en/articles/6825453-chatgpt-release-notes) for the Linux preview. LXE currently uses Debian 12. Neither vendor lists anyOS as a supported platform.

The Claude and ChatGPT local package installations passed on disposable anyOS guests. The tests verified each desktop ID, launcher and app icon from the stopped image. ChatGPT's 1024-pixel pixmap was scaled to a 128-pixel icon. With the vendor package and its staging copy on disk, a 4 GiB test image ran out of space before ChatGPT extraction. The guest test now uses a private overlay on the shared UEFI baseline. Fresh guests also fetched both complete vendor packages over HTTPS and verified their SHA-256 digests.

Both apps are marked **Tested, limited**. Claude reached the welcome screen and cookie choices after fixes to [local socket messages](https://github.com/brianmayclone/anyos/issues/1795) and [D-Bus signal handling](https://github.com/brianmayclone/anyos/issues/1799). ChatGPT reached the sign-in screen with guest networking enabled after the [LXE thread creation fix](https://github.com/brianmayclone/anyos/issues/1784). ChatGPT was not tested with an account.

Claude Desktop 19.28495.1 was later installed from the App Store and signed in with an email code in a guest. It answered a question in an incognito chat and was still signed in after closing and reopening it. Two problems were seen: a question from the app [hid behind its main window](https://github.com/brianmayclone/anyos/issues/2257), which has been changed since but not repeated with Claude, and the app warns that it finds [no keyring](https://github.com/brianmayclone/anyos/issues/2258). Local code sessions, voice and extensions are unverified.

Follow [issue #20](https://github.com/brianmayclone/anyos/issues/20) for the remaining compatibility work.

## Claude Code

The package holds one program without a desktop entry or an icon. LXE adds an
entry with `Terminal=true` and publishes `Claude Code.app`, which opens a
Terminal window and runs the program as the Linux user. Entries of other
packages with `Terminal=true` stay out of Finder.

The program belongs to the Linux base, so it cannot update itself. A new
version comes with a new reviewed pin. The APT channel of Anthropic is signed
with the same key as the one for Claude Desktop.

With the installer of Anthropic, version 2.1.357 was signed in and answered
questions with `-p` and in its own interface. Version 2.1.352 from the App
Store was opened up to its sign-in menu, also after a restart of anyOS.

Version 2.1.358 from the installer worked for an hour in a virtual machine, with
three sessions at once against a mock server and without an account. They ran
commands, git and ripgrep, read long outputs, changed files and kept commands in
the background. Dropped and sleeping connections, 40 seconds without a network,
Ctrl+C, Esc, a pasted text of 64 KB and `tmux` were part of it. Before
[issue #2850](https://github.com/brianmayclone/anyos/issues/2850) was fixed, no
new session started after about 25 minutes. Remote Control needs an account and is
untested. The installation with npm works too, checked with Node.js 18.

On a real notebook over Wi-Fi the program could not
reach Anthropic. Fixes for [large packets](https://github.com/brianmayclone/anyos/issues/2278)
and [IPv6 addresses](https://github.com/brianmayclone/anyos/issues/2284) passed
in guests and are not confirmed on that notebook yet. See
[issue #2241](https://github.com/brianmayclone/anyos/issues/2241) for what had
to change in LXE and the Terminal.

## Checking shell startup

Run `python3 tests/compat/shell_wakeup.py --output build/check-shell-wakeup`
to measure shell output, pipe closure, child notification and nonblocking
reaping without launching a vendor app. The probe repeats both the
`signalfd` and signal-handler paths three times. It runs offline on the
shared UEFI image and removes its disposable disk when finished.

## Updating the reviewed packages

1. Check the stable APT metadata from [Microsoft](https://packages.microsoft.com/repos/code/dists/stable/InRelease), Anthropic for [Claude Desktop](https://downloads.claude.ai/claude-desktop/apt/stable/dists/stable/Release) and [Claude Code](https://downloads.claude.ai/claude-code/apt/stable/dists/stable/Release) and [OpenAI](https://persistent.oaistatic.com/codex-app-prod/linux/deb/dists/stable/InRelease). Verify the detached Release.gpg or inline InRelease signature with `gpgv`. The Microsoft [signing key](https://packages.microsoft.com/keys/microsoft.asc) used here has fingerprint `BC528686B50D79E339D3721CEB3E94ADBE1229CF`. The Anthropic [signing key](https://downloads.claude.ai/claude-desktop/key.asc) used here has fingerprint `31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE`. The OpenAI key has fingerprint `3BFA0E4AE8B8CC16A2D9BA684A3B4A566C4660E4`. The initial OpenAI key came from the official package over HTTPS, so that first signature check shares the package's trust source. Check key changes with the vendor independently.
2. Verify `main/binary-amd64/Packages` against the signed SHA-256 and size. Check its selected package stanza against the downloaded archive. Inspect control metadata, files and desktop entries without executing maintainer scripts. Update [the package table](../../libs/liblxecore/src/vendor.rs), selecting dependencies available on the configured base.
   For VS Code, resolve the versioned Microsoft download URL in the table above and record the stable release directory on `vscode.download.prss.microsoft.com`. The Store uses this CDN because the anyOS HTTPS client failed to negotiate TLS with the Microsoft APT host during [the Store test](https://github.com/brianmayclone/anyos/issues/700). The CDN file must match both the length and SHA-256 from the signed APT index.
3. Put the reviewed originals in a private directory as `code.deb`, `claude-desktop.deb`, `claude-code.deb` and `chatgpt.deb`. Run the optional host test with `dpkg-deb` available, then exercise the installed anyOS image in a fresh output directory for each app. Omit `--deb` to test the guest's direct download. Add `--launch` to check for a visible X11 window in a separate offline boot.

```sh
export LXE_VENDOR_DIR=/path/to/private/packages
cargo test --locked -p liblxecore --features host --target x86_64-unknown-linux-gnu -- --include-ignored
python3 tests/compat/vendor_desktops.py code --output build/test-code --deb "$LXE_VENDOR_DIR/code.deb" --launch
python3 tests/compat/vendor_desktops.py claude-desktop --output build/test-claude --deb "$LXE_VENDOR_DIR/claude-desktop.deb"
python3 tests/compat/vendor_desktops.py chatgpt --output build/test-chatgpt --deb "$LXE_VENDOR_DIR/chatgpt.deb"
```

To repeat a startup check without reinstalling, pass the stopped installation
overlay from the current shared base. The launch uses a disposable snapshot.
Networking is disabled during launch unless you add `--online`.

```sh
python3 tests/compat/vendor_desktops.py chatgpt --image build/test-chatgpt/guest.qcow2 --output build/recheck-chatgpt --launch --online
```

The check requires a presented window and a running launcher after 35 seconds.
It rejects the known ChatGPT startup policy error even when its dialog is visible.
Inspect the screenshot separately to confirm the screen reached. This check
does not exercise sign-in or send a chat message.
