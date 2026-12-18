# Installing Visual Studio Code, Claude Desktop and ChatGPT in LXE

The Store uses the same installer as the anyOS terminal. On an x86-64 system with LXE installed, choose an application.

```text
lxe desktop-install code
lxe desktop-install claude-desktop
lxe desktop-install chatgpt
```

LXE fetches the pinned amd64 package over HTTPS, verifies its exact length and SHA-256, installs Debian dependencies and streams the vendor payload through Debian archive tools. It skips vendor maintainer scripts and leaves the configured APT sources alone. No vendor binaries ship with anyOS. A version change requires a new reviewed pin.

The resulting applications appear in Finder under **Applications** alongside native apps. The launcher uses the Linux desktop entry and starts as a non-root Linux user. No sandbox-disabling flags are added.

A local download also works. Use the matching file from the table and pass its anyOS path as the final argument. The same verification applies. LXE still needs network access for uncached Debian dependencies. Leave space for the archive, its staging copy, the installed files and Debian packages.

```text
lxe desktop-install code /Downloads/code.deb
lxe desktop-install claude-desktop /Downloads/claude-desktop.deb
lxe desktop-install chatgpt /Downloads/chatgpt.deb
```

| Original package | Archive | Application files | Finder bundle |
| --- | ---: | ---: | --- |
| [Visual Studio Code 1.151.0](https://update.code.visualstudio.com/1.151.0/linux-deb-x64/stable) | 251 MiB | 956 MiB | `Visual Studio Code.app` |
| [Claude 19.28495.1](https://downloads.claude.ai/claude-desktop/apt/stable/pool/main/c/claude-desktop/claude-desktop_19.28495.1_amd64.deb) | 191 MiB | 679 MiB | `Claude.app` |
| [ChatGPT 26.1212.42035](https://persistent.oaistatic.com/codex-app-prod/linux/deb/pool/main/c/chatgpt/chatgpt_26.1212.42035_amd64.deb) | 510 MiB | 1,574 MiB | `ChatGPT.app` |

## Compatibility

**Visual Studio Code** is available in Discover under Development. On a fresh guest, LXE verified the local Microsoft archive and installed the Debian dependencies. Finder received the `com.microsoft.VSCode.desktop` launcher and a 128-pixel icon from the package. The original `code --version` CLI reported 1.151.0 x64 as a non-root Linux user and exited successfully.

The registered desktop entry starts Electron with [private network and PID namespaces](https://github.com/brianmayclone/anyos/issues/648) for its sandboxed child. In the guest, `lxe desktop-run com.microsoft.VSCode.desktop` opened the workbench. **Ctrl+N** created a text editor, **Ctrl+S** opened the Save As dialog and the file was written to the Linux home directory.

After the [memory reservation fix](https://github.com/brianmayclone/anyos/issues/682), the shell helper exited successfully and the editor opened under a standard anyOS account without the earlier timeout. We saved a Python file, closed its tab with **Ctrl+W** and reopened it with **Ctrl+O**. The text and Python syntax highlighting were preserved.

At 1024 × 768 the GTK file chooser can clip the buttons. In the English dialog, **Alt+S** saves and **Alt+O** opens the selected file. Startup can still be slow. Extensions and the integrated terminal have not been verified. Follow [issue #639](https://github.com/brianmayclone/anyos/issues/639) for current test results.

[Anthropic includes Debian 12](https://support.claude.com/en/articles/10065433-install-claude-desktop) in its supported Linux versions. [OpenAI lists Debian 13](https://help.openai.com/en/articles/6825453-chatgpt-release-notes) for the Linux preview. LXE currently uses Debian 12. Neither vendor lists anyOS as a supported platform.

The Claude and ChatGPT local package installations passed on disposable anyOS guests. The tests verified each desktop ID, launcher and app icon from the stopped image. ChatGPT's 1024-pixel pixmap was scaled to a 128-pixel icon. With the vendor package and its staging copy on disk, a 4 GiB test image ran out of space before ChatGPT extraction. The test now provisions 6 GiB. Fresh guests also fetched both complete vendor packages over HTTPS and verified their SHA-256 digests.

Both apps are marked **Tested, limited**. Claude exited before opening a window. ChatGPT started its own Linux executable, but the offline test did not observe a window during its startup interval. No account, sign-in or chat data was used. Follow [issue #20](https://github.com/brianmayclone/anyos/issues/20) for the remaining compatibility work.

## Updating the reviewed packages

1. Check the stable APT metadata from [Microsoft](https://packages.microsoft.com/repos/code/dists/stable/InRelease), [Anthropic](https://downloads.claude.ai/claude-desktop/apt/stable/dists/stable/Release) and [OpenAI](https://persistent.oaistatic.com/codex-app-prod/linux/deb/dists/stable/InRelease). Verify the detached Release.gpg or inline InRelease signature with `gpgv`. The Microsoft [signing key](https://packages.microsoft.com/keys/microsoft.asc) used here has fingerprint `BC528686B50D79E339D3721CEB3E94ADBE1229CF`. The Anthropic [signing key](https://downloads.claude.ai/claude-desktop/key.asc) used here has fingerprint `31DDDE24DDFAB679F42D7BD2BAA929FF1A7ECACE`. The OpenAI key has fingerprint `3BFA0E4AE8B8CC16A2D9BA684A3B4A566C4660E4`. The initial OpenAI key came from the official package over HTTPS, so that first signature check shares the package's trust source. Check key changes with the vendor independently.
2. Verify `main/binary-amd64/Packages` against the signed SHA-256 and size. Check its selected package stanza against the downloaded archive. Inspect control metadata, files and desktop entries without executing maintainer scripts. Update [the package table](../../libs/liblxecore/src/vendor.rs), selecting dependencies available on the configured base.
   For VS Code, resolve the versioned Microsoft download URL in the table above and record the stable release directory on `vscode.download.prss.microsoft.com`. The Store uses this CDN because the anyOS HTTPS client failed to negotiate TLS with the Microsoft APT host during [the Store test](https://github.com/brianmayclone/anyos/issues/700). The CDN file must match both the length and SHA-256 from the signed APT index.
3. Put the reviewed originals in a private directory as `code.deb`, `claude-desktop.deb` and `chatgpt.deb`. Run the optional host test with `dpkg-deb` available, then exercise the installed anyOS image in a fresh output directory for each app. Omit `--deb` to test the guest's direct download. Add `--launch` to check for a visible X11 window in a separate offline boot.

```sh
export LXE_VENDOR_DIR=/path/to/private/packages
cargo test --locked -p liblxecore --features host --target x86_64-unknown-linux-gnu -- --include-ignored
python3 tests/compat/vendor_desktops.py code --output build/test-code --deb "$LXE_VENDOR_DIR/code.deb" --launch
python3 tests/compat/vendor_desktops.py claude-desktop --output build/test-claude --deb "$LXE_VENDOR_DIR/claude-desktop.deb"
python3 tests/compat/vendor_desktops.py chatgpt --output build/test-chatgpt --deb "$LXE_VENDOR_DIR/chatgpt.deb"
```
