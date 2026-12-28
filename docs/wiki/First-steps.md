# First steps

![The launcher above the Dock](../../assets/screenshots/anyos-launcher.png)

- **Dock:** your pinned and open programs. Right-click an icon to keep it there or to
  quit the program.
- **Launcher:** the first icon in the Dock, or the Windows key. Start typing to find
  a program.
- **Quick Search:** press **Alt+R** and type.
- **Finder:** your files and programs.
- **Menu bar:** the menus of the active program, on the right network, sound and clock.

![Quick Search finds the calculator](../../assets/screenshots/anyos-quick-search.png)

When you open a program for the first time, anyOS can ask what it may do. You can change
this later in **Settings → Apps**.

![Question about the rights of a program](../../assets/screenshots/anyos-permission.png)

## Microphone, sound and screen

anyOS asks when a program wants to record from the microphone, record what the computer
plays, use the camera or record the screen. The question names the program. Choose
**Allow once** or **Deny**. To end a recording, open the sound menu in the menu bar and
choose **Stop recording**.

## Videos

**Video Player** plays videos with sound. Change the volume with the slider or with the
up and down arrow keys.

## Useful keys

| Keys | What happens |
| --- | --- |
| Windows key | Open the launcher |
| Alt+R | Quick Search |
| Alt+Tab | Next window |
| Alt+F4 | Close the window |
| Alt+Enter | Full screen, in programs that support it |
| Windows+L | Lock the screen |
| Ctrl+Esc | Show open windows and their keys |

You can add keys of your own in **Settings → Keyboard Shortcuts**.

## An account for everyday use

**root** may change everything, so use another account for daily work. Open
**Terminal** as root:

```sh
adduser anna
passwd anna
```

The second command asks for the password. Then sign out and sign in as the new user.
Give every account a password.

## Next

- [Get online](Wi-Fi-and-drivers.md)
- [Install updates](Updates.md)
- [Get programs](App-Store.md)
- [Change settings](Settings.md)
