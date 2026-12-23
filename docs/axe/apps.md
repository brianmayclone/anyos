# Modern Android apps and games

[Back to AXE](README.md) · [App compatibility](../app-compatibility.md)

Current releases from F-Droid and IzzyOnDroid, tested on 23 and 24 December 2026.
142 packages were tried, 65 of them games. The selection holds well-known apps
and recently updated games. It is not a random sample.

| | Tried | Start on the Linux host |
|---|---:|---:|
| All | 142 | 142 |
| Games | 65 | 65 |
| Apps | 77 | 77 |
| Only with ARM64 code, translated | 28 | 28 |

## What the columns mean

**Starts on the Linux host** is an automatic check of the AXE runtime outside
anyOS: the app drew its window and was still running after a tap and a change
of the window size. It does not say that every function works.

**In anyOS** is a test by hand in a virtual machine as an ordinary user, with
software graphics. Most apps were tested without a network, those that loaded
something from the Internet with one. **✓** means that the app was used for
its purpose. **?** means that it opened and reacted, but its main task was not
tried. **✗** means that it did not get that far. An empty field means that the
app was not tried there. 82 apps were.

## Known limits

- Firefox loads pages in processes that its package does not declare as isolated.
  They have the rights of the app, on a phone as well.
- Firefox needs about 3 GB of memory for one page.
- Google Play services are unavailable. Encrypted packages and separate data
  files (OBB) are not supported.
- Recording sound and the camera are not available. Apps get no list of wireless
  networks.
- Programs that use AVX-512 without asking the system for it end with an error on
  processors that have it.
- An app can open and save single files that you choose. It cannot ask for a
  whole folder, and it has to ask again after it was restarted.

## Games

| Name | Version | Native code | Starts on the Linux host | In anyOS |
|---|---|---|---|---|
| 2048 (Privacy Friendly) | 1.4.2 | none | ✓ |  |
| 21Life | 9.3.2 | ARM64 | ✓ |  |
| 99Managers Futsal Edition | v1.0.0 | ARM64 | ✓ |  |
| Armbat | 0.2.1 | ARM64 | ✓ | **?** Opened its empty start page. No app was added. |
| Arrow Escape: Infinite Puzzle | 1.0.16 | x86-64 | ✓ |  |
| Bati: Fitness RPG | 3.1.0 | ARM64 | ✓ |  |
| Block Blast | 1.0.7 | x86-64 | ✓ |  |
| Block Sort - Reassemble Grid | 1.0.1 | x86-64 | ✓ |  |
| BlockDrop: Block Puzzle | 1.0.82 | x86-64 | ✓ | **✓** Placed blocks in a running game. |
| Brogue CE Android | 1.16.0.2 | x86-64 | ✓ | **?** Opened the main menu. No game was started. |
| Cards With Cats | 1.6.1 | x86-64 | ✓ |  |
| CBG -- Clavierhaus BackGammon | 1.0.6 | ARM64 | ✓ | **?** Opened the settings of a match against GNU Backgammon. Nothing was played. |
| Chess | 10.8.0 | x86-64 | ✓ |  |
| Color Stack: Logic Block Sort | 1.0.0 | x86-64 | ✓ |  |
| Colorgram | 1.0.5 | x86-64 | ✓ |  |
| Como | 3.0.1 | x86-64 | ✓ |  |
| Couch & Cookies | 2.0.1 | ARM64 | ✓ | **?** Godot. Opened the main menu. |
| Dacit | 3.0.7 | x86-64 | ✓ |  |
| Daily Crossword | 1.0.2 | x86-64 | ✓ |  |
| Dima Defense ⚔️ | 1.4.1 | x86-64 | ✓ |  |
| Disc Tracker | 0.28.1 | ARM64 | ✓ |  |
| Dolphin Emulator | 2603a | x86-64 | ✓ | **✗** Ends at start on processors with AVX-512, which anyOS does not offer to programs yet. |
| Dungeon Crawl Stone Soup | 0.35.0-2-g68a83ab4c3 | x86-64 | ✓ | **?** Started the game up to the choice of the kind of game. |
| Easter Eggs | 5.8.2 | x86-64 | ✓ |  |
| Echo Tiles - Play Your Music | 1.0.2 | x86-64 | ✓ |  |
| Endless Sky | 0.11.4-64 | ARM64 | ✓ |  |
| Forkyz | 88 | x86-64 | ✓ | **?** Opened the start page and its menu to add puzzles. No puzzle was loaded. |
| GoDroid | 1.6.1 | ARM64 | ✓ | **✓** Played moves against GNU Go, which runs as an ARM64 program of its own. |
| Goose: Tap & Fly Arcade | 1.0.1 | x86-64 | ✓ |  |
| HyleX (Entropy / Hyle 7) | 1.2.0 | x86-64 | ✓ |  |
| Idle Fantasy | 2.3.6 | x86-64 | ✓ |  |
| Infra Arcana | 24.0.0.2 | x86-64 | ✓ | **?** Started a new journey and reached the choice of background. |
| J2ME Loader | 1.9.1 | x86-64 | ✓ | **?** Opened the start page with a question for its folder. No game was loaded. |
| Lichess | 0.32.4 | ARM64 | ✓ | **?** Flutter. Loaded the start page with current tournaments and opened the puzzles page. No game was played. |
| Luanti | 5.18.1 | x86-64 | ✓ | **?** 3D. Switched tabs in the main menu. Games must be downloaded first. |
| Ludo | 1.0.5 | x86-64 | ✓ |  |
| MA Word Maker | v2.6.13 | ARM64 | ✓ |  |
| Mahjong Solitaire | 1.0.8 | x86-64 | ✓ |  |
| Mahjong Solitaire | 1.5.0 | x86-64 | ✓ |  |
| Match 3 | 1.0.18 | x86-64 | ✓ |  |
| Matewave: Offline Chess & AI | 2.0.0 | x86-64 | ✓ | **?** Went through the introduction to the profile page. |
| Mindustry | 8-fdroid-160.8 | x86-64 | ✓ | **?** 3D. Opened the map list for a custom game. Nothing was played. |
| Misty Cube: Memory Path Puzzle | 1.0.1 | x86-64 | ✓ |  |
| MoveAPiece: Offline Chess | 1.13.0 | x86-64 | ✓ |  |
| Nonogram | 1.0.10 | x86-64 | ✓ |  |
| Open Sudoku | 5.0.6 | x86-64 | ✓ | **?** Opened a puzzle. No number was entered. |
| OpenSGolf | 0.9.20 | x86-64 | ✓ | **?** Opened the start page. Nothing was played. |
| OpenTTD | 14.1.rev128 | x86-64 | ✓ | **?** Opened the title screen with its moving map and the list of saved games. No game was started. |
| Planes Android | 0.5.0.8 | x86-64 | ✓ |  |
| Pocket Foundry | 0.9.7 | ARM64 | ✓ |  |
| PPSSPP | v2.0 | x86-64 | ✓ | **?** Opened the list of games. No game was loaded. |
| Puzzle Games | 2.0.9 | x86-64 | ✓ |  |
| PySolFC | 3.7.0 | ARM64 | ✓ | **✗** Python 3.14. Still unpacking its help files after more than 35 seconds. No game was reached. |
| Queens | 1.0.12 | x86-64 | ✓ |  |
| Quiet Grid: Logic Puzzles | 1.17.0 | x86-64 | ✓ |  |
| RetroArch | 1.22.2 | x86-64 | ✓ | **?** Opened the main menu. No game was loaded. |
| Ruffle | 0.261214 | x86-64 | ✓ | **?** Opened the start page. No file was opened. |
| Runny: Pixel Endless Runner | 1.0.0 | x86-64 | ✓ | **✓** Played a run with music, score and coins. |
| Shikaku | 1.0.3 | x86-64 | ✓ |  |
| Square Chess | 1.9.0 | ARM64 | ✓ |  |
| SuperTuxKart | 1.4 | x86-64 | ✓ | **✓** 3D. Clicked through the menus and drove in the tutorial race with music. |
| TheXTech | 1.7.4.3 | x86-64 | ✓ | **?** Opened the start screen. |
| Torch Client | 0.1.16 | ARM64 | ✓ |  |
| Unciv | 5.0.7 | x86-64 | ✓ |  |
| Water Sort | 1.0.27 | x86-64 | ✓ |  |

## Apps

| Name | Version | Native code | Starts on the Linux host | In anyOS |
|---|---|---|---|---|
| Aegis Authenticator | 3.4.3 | x86-64 | ✓ |  |
| Amaze File Manager | 3.11.5 | x86-64 | ✓ | **?** Opened a folder. No file was changed. |
| AndStatus | 62.03 | none | ✓ |  |
| AnkiDroid: Flashcards | 2.25.3 | x86-64 | ✓ |  |
| AntennaPod - Podcast Player | 3.13.0 | x86-64 | ✓ | **?** Opened the start page. No podcast was added. |
| App Manager | 4.1.1 | x86-64 | ✓ | **?** Went through the first start. The list of apps stays empty. |
| Aurora Store | 4.8.6 | x86-64 | ✓ | **?** Went through the setup, restarted itself in the same window and showed its sign-in page. No sign-in. |
| Baby Dots | 1.10.0 | none | ✓ | **?** Showed the moving shapes. |
| Breezy Weather | 6.2.3_freenet | x86-64 | ✓ | **?** Opened the search for a place. No forecast was loaded. |
| Briar | 1.5.24 | x86-64 | ✓ | **?** Opened the page for a new account. No account was created. |
| Catima — Loyalty Card Wallet | 2.46.1 | x86-64 | ✓ |  |
| Dicio assistant | 4.2 | x86-64 | ✓ | **?** Opened the start page. It cannot listen without the microphone. |
| Droid-ify | 0.7.8 | x86-64 | ✓ | **?** Loaded the list of apps from the internet, which took about a minute. No app was installed. |
| DuckDuckGo Privacy Browser | 5.306.0 | x86-64 | ✓ | **?** Went through two pages of the introduction. No web page was opened. |
| Element Classic | 1.6.62 | x86-64 | ✓ | **?** Opened the start page and the sign-in page. No sign-in. |
| Element X - Secure Chat & Call | 26.12.0 | x86-64 | ✓ | **?** Opened the start page. No sign-in. |
| F-Droid | 2.1.0-alpha1 | x86-64 | ✓ |  |
| FairEmail | 1.2344 | x86-64 | ✓ |  |
| Fennec F-Droid | 162.0.0 | ARM64 | ✓ | **✓** Went through the introduction, entered an address and loaded wikipedia.org. The first page takes about 20 seconds. |
| Fossify Calendar | 1.12.2 | x86-64 | ✓ | **?** Opened a day from the month view. |
| Fossify Gallery | 1.14.3 | x86-64 | ✓ |  |
| GitNex for Forgejo and Gitea | 15.1.0 | x86-64 | ✓ | **?** Opened the sign-in page and its list of providers. No sign-in. |
| Godot Editor 3 | 3.6.3.stable | ARM64 | ✓ |  |
| Godot Engine 4 (release) | 4.7.2.stable | ARM64 | ✓ |  |
| Home Assistant | 2026.11.1-minimal | x86-64 | ✓ | **?** Searched the network for a server. It needs an own server. |
| Immich | 3.4.3 | x86-64 | ✓ | **?** Flutter. Opened the settings. It needs an own server. |
| Impress Remote | 2.6.1 | none | ✓ |  |
| Jami | 20261208-01 | x86-64 | ✓ | **?** Opened the page to create an account. No account was created. |
| Jellyfin | 2.7.3 | x86-64 | ✓ | **?** Opened the search for servers. It needs an own server. |
| Joplin | 3.7.14 | x86-64 | ✓ | **?** Opened a note of the welcome notebook. Nothing was written. |
| Just (Video) Player | 0.217 | ARM64 | ✓ | **?** Opened the start page. No video was played. |
| K-9 Mail | 26.1 | x86-64 | ✓ | **?** Went from the welcome page to adding an account. No account was added. |
| KDE Connect | 1.37.6 | x86-64 | ✓ | **?** Opened its menu. No device was paired. |
| KeePassDX Passkey Vault | 4.6.2 | x86-64 | ✓ | **?** Opened the start page. No vault was created. |
| Key Mapper | 4.7.2-foss | x86-64 | ✓ |  |
| KOReader | v2026.07.1 | ARM64 | ✓ | **?** Opened its quick start guide. |
| LibreOffice Viewer | 26.2.7.3 | ARM64 | ✓ | **?** Opened its start page and the file dialog of anyOS. No document was opened. |
| Librera Reader | 10.3.0-fdroid | x86-64 | ✓ | **✓** Opened the included book Alice in Wonderland and showed its first page. |
| LibreTorrent | 4.1.1 | x86-64 | ✓ | **?** Opened the empty list. Nothing was loaded. |
| LibreTube | 32.1 | none | ✓ | **?** Opened the pages for subscriptions. No video was played. |
| LocalSend | 1.19.1 | ARM64 | ✓ | **?** Flutter. Opened the settings. No file was sent. |
| Markor | 2026.10.0 | none | ✓ |  |
| Mastodon | 2.13.8 | none | ✓ | **?** Loaded the list of servers from the internet. No sign-in. |
| Material Files | 1.7.5 | x86-64 | ✓ | **?** Opened its menu to create files. The list of files stays empty without a permission. |
| mpv-android | 2026-09-17-release | x86-64 | ✓ | **?** Opened the settings. No video was played. |
| Mullvad VPN: privacy is a universal right | 2026.14 | x86-64 | ✓ | **?** Opened the sign-in page and the settings. No connection was made. |
| MuPDF viewer | 1.28.5a | ARM64 | ✓ | **✓** Read a PDF, chosen in the file dialog of anyOS and opened from the Finder. |
| Neo Store | 1.3.3 | x86-64 | ✓ |  |
| NewPipe | 0.29.3 | x86-64 | ✓ | **✓** Played a live video with picture and used its controls. |
| Nextcloud | 35.1.1 | x86-64 | ✓ | **?** Opened the start page. No sign-in. |
| Nextcloud Notes | 35.1.0 | x86-64 | ✓ |  |
| NotallyX - Quick Notes/Tasks | 7.11.4 | x86-64 | ✓ | **✓** Wrote a note, saved a backup to the desktop and imported it again. |
| Obtainium | 1.7.4 | ARM64 | ✓ | **?** Flutter. Went through the notes at the first start. No app was added. |
| Open Camera | 1.57 | none | ✓ | **✗** Opens, but there is no camera and no way to allow one yet. |
| openHAB | 3.21.1 | none | ✓ | **?** Went through the introduction. It needs an own server. |
| OpenKeychain: Easy PGP | 6.0.4 | none | ✓ | **?** Opened the pages to create a key. No key was created. |
| Organic Maps・Offline Map & GPS | 2026.12.02-5-FDroid | x86-64 | ✓ | **?** Started and reported the missing connection. No map was loaded. |
| OsmAnd~ | 5.5.4 | ARM64 | ✓ | **?** Opened the welcome page with a suggested map. No map was loaded. |
| OSS Document Scanner | 2.00.3.169 | ARM64 | ✓ | **?** Opened the start page and its import menu. No document was read. |
| Pachli for Mastodon | 3.11.0 | x86-64 | ✓ | **?** Opened the sign-in page and its help. No sign-in. |
| Proton VPN (non-reproducible builds) | 5.22.38.0 | x86-64 | ✓ | **?** Opened the start page. No sign-in and no connection. |
| qBitController | 2.3.1 | x86-64 | ✓ |  |
| Shader Editor | 2.37.0 | x86-64 | ✓ | **✓** Showed the source and the moving picture of the example at 60 frames per second. |
| SimpleX Chat | 7.1.9 | ARM64 | ✓ | **?** Opened the page to create a profile. No profile was created. |
| Tasks.org: Open-source To-Do Lists & Reminders | 15.14.2 | x86-64 | ✓ | **?** Opened the empty list of tasks. No task was added. |
| Termux | 0.119.0-beta.3 | x86-64 | ✓ | **✗** The setup stops because two of its files differ only in letter case. |
| Thunderbird: Free Your Inbox | 26.1 | x86-64 | ✓ | **?** Went from the welcome page to the page for a new account. |
| Tomato | 2.0.1 | x86-64 | ✓ |  |
| Tor VPN Beta | 1.10.0Beta | ARM64 | ✓ | **?** Go and Rust. Opened the welcome page. No connection was made. |
| Tower Collector | 3.0.2 | none | ✓ |  |
| TrackerControl | 2026.11.01 | x86-64 | ✓ |  |
| Tusky | 33.1 | x86-64 | ✓ | **?** Opened the sign-in page and its help. No sign-in. |
| Tuta Mail | 373.261126.0 | x86-64 | ✓ |  |
| VLC | 3.7.2 | x86-64 | ✓ | **✓** Played a local video that was opened from the Finder. The sound was not checked. |
| WiFiAnalyzer | 3.3.1 | none | ✓ | **✗** Opens and switches between its pages, but gets no networks from anyOS. |
| Wikipedia | r/50625-r-2026-12-14 | x86-64 | ✓ | **?** Went through the first pages of the introduction. No article was opened. |
| Xtra | 2.61.1 | x86-64 | ✓ |  |
