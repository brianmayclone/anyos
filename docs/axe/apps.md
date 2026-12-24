# Modern Android apps and games

[Back to AXE](README.md) · [App compatibility](../app-compatibility.md)

Current releases from F-Droid and IzzyOnDroid, tested on 23 and 24 December 2026.
149 packages were tried, 65 of them games. The selection holds well-known apps
and recently updated games. It is not a random sample.

| | Tried | Start on the Linux host |
|---|---:|---:|
| All | 149 | 149 |
| Games | 65 | 65 |
| Apps | 84 | 84 |
| Only with ARM64 code, translated | 28 | 28 |

## What the columns mean

**Starts on the Linux host** is an automatic check of the AXE runtime outside
anyOS: the app drew its window and was still running after a tap and a change
of the window size. It does not say that every function works.

**In anyOS** is a test by hand in a virtual machine as an ordinary user, with
software graphics. Most apps were tested without a network, those that loaded
something from the Internet with one. **✓** means that the app was used for
its purpose. **?** means that it opened and reacted, but its main task was not
tried. **✗** means that it did not get that far.


## Known limits

- Firefox loads pages in processes that its package does not declare as isolated.
  They have the rights of the app, on a phone as well.
- Firefox needs about 3 GB of memory for one page.
- Google Play services are unavailable. Encrypted packages and separate data
  files (OBB) are not supported.
- An app can record sound. anyOS asks at every recording, and the app hears
  silence until you allow it. Only the main process of an app can record.
- Apps that show the wireless networks around get them after you agreed. anyOS
  does not know the width of their channels.
- The camera, the location, contacts and the calendar are not available. A
  notification says so when an app asks. Some apps close then.
- Programs that use AVX-512 without asking the system for it end with an error on
  processors that have it.
- An app has to ask again for a single file after it was restarted. It can keep a
  folder that you have opened for it.
- Apps for music, pictures and videos can ask for these files of yours. anyOS
  asks you once for each kind while the app runs. The app can read the files, not
  change them. Some apps look as if they had deleted one, but your file stays.
- What an app saves in its shared storage stays there. Finder does not show it.
- Notifications appear on the desktop, at most a few in a row. A click on one does
  not open the app yet.

## Games

| Name | Version | Native code | Starts on the Linux host | In anyOS |
|---|---|---|---|---|
| 2048 (Privacy Friendly) | 1.4.2 | none | ✓ | **?** Skipped the introduction and reached the choice of a board. No game was started. |
| 21Life | 9.3.2 | ARM64 | ✓ | **?** Opened the start page with sign-in and quick game. Nothing was played. |
| 99Managers Futsal Edition | v1.0.0 | ARM64 | ✓ | **?** Godot. Reached the choice of the language, the first start takes more than 20 seconds. Nothing was played. |
| Armbat | 0.2.1 | ARM64 | ✓ | **?** Opened its empty start page. No app was added. |
| Arrow Escape: Infinite Puzzle | 1.0.16 | x86-64 | ✓ | **?** Opened the choice of a difficulty. Nothing was played. |
| Bati: Fitness RPG | 3.1.0 | ARM64 | ✓ | **?** Opened its start page. Nothing was entered. |
| Block Blast | 1.0.7 | x86-64 | ✓ | **?** Started the first level. No move was made. |
| Block Sort - Reassemble Grid | 1.0.1 | x86-64 | ✓ | **?** Opened the list of levels. Nothing was played. |
| BlockDrop: Block Puzzle | 1.0.82 | x86-64 | ✓ | **✓** Placed blocks in a running game. |
| Brogue CE Android | 1.16.0.2 | x86-64 | ✓ | **?** Opened the main menu. No game was started. |
| Cards With Cats | 1.6.1 | x86-64 | ✓ | **?** Opened the choice for a new match. Nothing was played. |
| CBG -- Clavierhaus BackGammon | 1.0.6 | ARM64 | ✓ | **?** Opened the settings of a match against GNU Backgammon. Nothing was played. |
| Chess | 10.8.0 | x86-64 | ✓ | **?** Opened the board for a game against the computer. No move was made. |
| Color Stack: Logic Block Sort | 1.0.0 | x86-64 | ✓ | **?** Opened the list of levels. Nothing was played. |
| Colorgram | 1.0.5 | x86-64 | ✓ | **?** Opened the list of levels. Nothing was played. |
| Como | 3.0.1 | x86-64 | ✓ | **?** Showed the current state from the internet. No sign-in. |
| Couch & Cookies | 2.0.1 | ARM64 | ✓ | **?** Godot. Opened the main menu. |
| Dacit | 3.0.7 | x86-64 | ✓ | **?** Opened an exercise. The recordings for it were not loaded. |
| Daily Crossword | 1.0.2 | x86-64 | ✓ | **?** Opened the archive of puzzles. No puzzle was solved. |
| Dima Defense ⚔️ | 1.4.1 | x86-64 | ✓ | **?** Opened the options from the main menu. Nothing was played. |
| Disc Tracker | 0.28.1 | ARM64 | ✓ | **?** Opened the empty bag. No disc was added. |
| Dolphin Emulator | 2603a | x86-64 | ✓ | **✗** Ends at start on processors with AVX-512, which anyOS does not offer to programs yet. |
| Dungeon Crawl Stone Soup | 0.35.0-2-g68a83ab4c3 | x86-64 | ✓ | **?** Started the game up to the choice of the kind of game. |
| Easter Eggs | 5.8.2 | x86-64 | ✓ | **?** Opened the overview of Android versions with its confetti. |
| Echo Tiles - Play Your Music | 1.0.2 | x86-64 | ✓ | **?** Started the included song up to its first tile. It was not played. |
| Endless Sky | 0.11.4-64 | ARM64 | ✓ | **?** Opened the main menu. No game was started. |
| Forkyz | 88 | x86-64 | ✓ | **?** Opened the start page and its menu to add puzzles. No puzzle was loaded. |
| GoDroid | 1.6.1 | ARM64 | ✓ | **✓** Played moves against GNU Go, which runs as an ARM64 program of its own. |
| Goose: Tap & Fly Arcade | 1.0.1 | x86-64 | ✓ | **✓** Played a round up to its end. |
| HyleX (Entropy / Hyle 7) | 1.2.0 | x86-64 | ✓ | **?** Opened the menu for a single player. Nothing was played. |
| Idle Fantasy | 2.3.6 | x86-64 | ✓ | **?** Went through the introduction. Nothing was played. |
| Infra Arcana | 24.0.0.2 | x86-64 | ✓ | **?** Started a new journey and reached the choice of background. |
| J2ME Loader | 1.9.1 | x86-64 | ✓ | **?** Opened the start page with a question for its folder. No game was loaded. |
| Lichess | 0.32.4 | ARM64 | ✓ | **?** Flutter. Loaded the start page with current tournaments and opened the puzzles page. No game was played. |
| Luanti | 5.18.1 | x86-64 | ✓ | **?** 3D. Switched tabs in the main menu. Games must be downloaded first. |
| Ludo | 1.0.5 | x86-64 | ✓ | **?** Opened the setup of a game against three computer players. Nothing was played. |
| MA Word Maker | v2.6.13 | ARM64 | ✓ | **?** Opened the first level. No word was entered. |
| Mahjong Solitaire | 1.0.8 | x86-64 | ✓ | **?** Started the first level. No pair was taken. |
| Mahjong Solitaire | 1.5.0 | x86-64 | ✓ | **?** Opened the list of levels. Nothing was played. |
| Match 3 | 1.0.18 | x86-64 | ✓ | **?** Opened the list of levels. Nothing was played. |
| Matewave: Offline Chess & AI | 2.0.0 | x86-64 | ✓ | **?** Went through the introduction to the profile page. |
| Mindustry | 8-fdroid-160.8 | x86-64 | ✓ | **?** 3D. Opened the map list for a custom game. Nothing was played. |
| Misty Cube: Memory Path Puzzle | 1.0.1 | x86-64 | ✓ | **?** Opened the daily challenge. Nothing was played. |
| MoveAPiece: Offline Chess | 1.13.0 | x86-64 | ✓ | **?** Opened the board for a game against Stockfish. No move was made. |
| Nonogram | 1.0.10 | x86-64 | ✓ | **?** Opened the list of levels. Nothing was played. |
| Open Sudoku | 5.0.6 | x86-64 | ✓ | **?** Opened a puzzle. No number was entered. |
| OpenSGolf | 0.9.20 | x86-64 | ✓ | **?** Opened the start page. Nothing was played. |
| OpenTTD | 14.1.rev128 | x86-64 | ✓ | **?** Opened the title screen with its moving map and the list of saved games. No game was started. |
| Planes Android | 0.5.0.8 | x86-64 | ✓ | **?** Opened the sign-in page. No sign-in. |
| Pocket Foundry | 0.9.7 | ARM64 | ✓ | **?** Opened, but calls the package from the store a modified copy. It was not continued. |
| PPSSPP | v2.0 | x86-64 | ✓ | **?** Opened the list of games. No game was loaded. |
| Puzzle Games | 2.0.9 | x86-64 | ✓ | **?** Opened the list of arithmetic puzzles. Nothing was played. |
| PySolFC | 3.7.0 | ARM64 | ✓ | **✗** Python 3.14. Still unpacking its help files after more than 35 seconds. No game was reached. |
| Queens | 1.0.12 | x86-64 | ✓ | **?** Started the first level. Nothing was solved. |
| Quiet Grid: Logic Puzzles | 1.17.0 | x86-64 | ✓ | **?** Opened the game 2048 with its rules. Nothing was played. |
| RetroArch | 1.22.2 | x86-64 | ✓ | **?** Opened the main menu. No game was loaded. |
| Ruffle | 0.261214 | x86-64 | ✓ | **?** Opened the start page. No file was opened. |
| Runny: Pixel Endless Runner | 1.0.0 | x86-64 | ✓ | **✓** Played a run with music, score and coins. |
| Shikaku | 1.0.3 | x86-64 | ✓ | **?** Opened the list of levels. Nothing was played. |
| Square Chess | 1.9.0 | ARM64 | ✓ | **✓** Started a game with evaluation and played a move. The ARM64 chess engine answered. |
| SuperTuxKart | 1.4 | x86-64 | ✓ | **✓** 3D. Clicked through the menus and drove in the tutorial race with music. |
| TheXTech | 1.7.4.3 | x86-64 | ✓ | **?** Opened the start screen. |
| Torch Client | 0.1.16 | ARM64 | ✓ | **?** Opened. It needs game data from another company, which was not loaded. |
| Unciv | 5.0.7 | x86-64 | ✓ | **?** Opened the choice of the language. This version was not played. |
| Water Sort | 1.0.27 | x86-64 | ✓ | **?** Went from a greeting to the main menu. Nothing was played. |

## Apps

| Name | Version | Native code | Starts on the Linux host | In anyOS |
|---|---|---|---|---|
| Aegis Authenticator | 3.4.3 | x86-64 | ✓ | **?** Opened the introduction. |
| Amaze File Manager | 3.11.5 | x86-64 | ✓ | **?** Opened a folder. No file was changed. |
| AndStatus | 62.03 | none | ✓ | **?** Opened the page to add an account. No account was added. |
| AnkiDroid: Flashcards | 2.25.3 | x86-64 | ✓ | **?** Opened the empty collection. No card was added. |
| AntennaPod - Podcast Player | 3.13.0 | x86-64 | ✓ | **?** Added a folder of the user as a podcast. Nothing was played. |
| App Manager | 4.1.1 | x86-64 | ✓ | **?** Listed itself, the only app that it can see, opened its menu and details. Nothing was changed. |
| Audio Recorder | 2.6.0 | x86-64 | ✓ | **✓** Recorded a test tone after anyOS had asked, and saved it as M4A. The app showed the recording. Before the permission and without a microphone it records silence. |
| Audio Spectrum Analyzer | 3.2 | none | ✓ | **✓** Showed a test tone of 1 kHz at 999.9 Hz. |
| Aurora Store | 4.8.6 | x86-64 | ✓ | **?** Went through the setup, restarted itself in the same window and showed its sign-in page. No sign-in. |
| Baby Dots | 1.10.0 | none | ✓ | **?** Showed the moving shapes. |
| Breezy Weather | 6.2.3_freenet | x86-64 | ✓ | **?** Opened the search for a place. No forecast was loaded. |
| Briar | 1.5.24 | x86-64 | ✓ | **?** Opened the page for a new account. No account was created. |
| Catima — Loyalty Card Wallet | 2.46.1 | x86-64 | ✓ | **?** Opened the page to add a card. Codes cannot be scanned without a camera. |
| Dicio assistant | 4.2 | x86-64 | ✓ | **?** Opened the start page. Listening was not tried. |
| Droid-ify | 0.7.8 | x86-64 | ✓ | **?** Loaded the list of apps from the internet, which took about a minute. No app was installed. |
| DuckDuckGo Privacy Browser | 5.306.0 | x86-64 | ✓ | **?** Went through two pages of the introduction. No web page was opened. |
| Element Classic | 1.6.62 | x86-64 | ✓ | **?** Opened the start page and the sign-in page. No sign-in. |
| Element X - Secure Chat & Call | 26.12.0 | x86-64 | ✓ | **?** Opened the start page. No sign-in. |
| F-Droid | 2.1.0-alpha1 | x86-64 | ✓ | **?** Loaded the list of apps from the internet and went through the first start. No app was installed. |
| FairEmail | 1.2344 | x86-64 | ✓ | **?** Opened the welcome page. No account was added. |
| Fennec F-Droid | 162.0.0 | ARM64 | ✓ | **✓** Went through the introduction, entered an address and loaded wikipedia.org. The first page takes about 20 seconds. |
| Fossify Calendar | 1.12.2 | x86-64 | ✓ | **?** Opened a day from the month view. |
| Fossify Clock | 1.6.0 | x86-64 | ✓ | **✓** A timer of four seconds ran out, and its notification appeared on the desktop. |
| Fossify Gallery | 1.14.3 | x86-64 | ✓ | **✓** Showed the pictures and videos of the user after the question of anyOS and opened one. Deleting it removed it only in the app, the file of the user stayed. |
| GitNex for Forgejo and Gitea | 15.1.0 | x86-64 | ✓ | **?** Opened the sign-in page and its list of providers. No sign-in. |
| Godot Editor 3 | 3.6.3.stable | ARM64 | ✓ | **?** Opened the list of projects. No project was created. |
| Godot Engine 4 (release) | 4.7.2.stable | ARM64 | ✓ | **?** Opened its store and loaded the list with pictures from the internet. No project was created. |
| Gramophone | 1.1.2 | x86-64 | ✓ | **✓** Asked for the music of the user, listed the songs with their covers and played one of them. |
| Home Assistant | 2026.11.1-minimal | x86-64 | ✓ | **?** Searched the network for a server. It needs an own server. |
| Immich | 3.4.3 | x86-64 | ✓ | **?** Flutter. Opened the settings. It needs an own server. |
| Impress Remote | 2.6.1 | none | ✓ | **?** Opened the page to add a computer. No computer was connected. |
| Jami | 20261208-01 | x86-64 | ✓ | **?** Opened the page to create an account. No account was created. |
| Jellyfin | 2.7.3 | x86-64 | ✓ | **?** Opened the search for servers. It needs an own server. |
| Joplin | 3.7.14 | x86-64 | ✓ | **?** Opened a note of the welcome notebook. Nothing was written. |
| Just (Video) Player | 0.217 | ARM64 | ✓ | **?** Opened the start page. No video was played. |
| K-9 Mail | 26.1 | x86-64 | ✓ | **?** Went from the welcome page to adding an account. No account was added. |
| KDE Connect | 1.37.6 | x86-64 | ✓ | **?** Opened its menu. No device was paired. |
| KeePassDX Passkey Vault | 4.6.2 | x86-64 | ✓ | **?** Opened the start page. No vault was created. |
| Key Mapper | 4.7.2-foss | x86-64 | ✓ | **?** Opened the list of key maps. The access it needs is not available. |
| KOReader | v2026.07.1 | ARM64 | ✓ | **?** Opened its quick start guide. |
| LibreOffice Viewer | 26.2.7.3 | ARM64 | ✓ | **?** Opened its start page and the file dialog of anyOS. No document was opened. |
| Librera Reader | 10.3.0-fdroid | x86-64 | ✓ | **✓** Opened the included book Alice in Wonderland and showed its first page. |
| LibreTorrent | 4.1.1 | x86-64 | ✓ | **?** Opened the empty list. Nothing was loaded. |
| LibreTube | 32.1 | none | ✓ | **?** Opened the pages for subscriptions. No video was played. |
| LocalSend | 1.19.1 | ARM64 | ✓ | **?** Flutter. Opened the settings. No file was sent. |
| Markor | 2026.10.0 | none | ✓ | **?** Went through the introduction. No note was written. |
| Mastodon | 2.13.8 | none | ✓ | **?** Loaded the list of servers from the internet. No sign-in. |
| Material Files | 1.7.5 | x86-64 | ✓ | **?** Listed the shared folders of the app and opened its menu to create files. No file was changed. |
| mpv-android | 2026-09-17-release | x86-64 | ✓ | **?** Opened the settings. No video was played. |
| Mullvad VPN: privacy is a universal right | 2026.14 | x86-64 | ✓ | **?** Opened the sign-in page and the settings. No connection was made. |
| MuPDF viewer | 1.28.5a | ARM64 | ✓ | **✓** Read a PDF, chosen in the file dialog of anyOS and opened from the Finder. |
| Neo Store | 1.3.3 | x86-64 | ✓ | **?** Opened the setup. No app was installed. |
| NewPipe | 0.29.3 | x86-64 | ✓ | **✓** Played a live video with picture and used its controls. |
| Nextcloud | 35.1.1 | x86-64 | ✓ | **?** Opened the start page. No sign-in. |
| Nextcloud Notes | 35.1.0 | x86-64 | ✓ | **?** Opened the start page. No account was added. |
| NotallyX - Quick Notes/Tasks | 7.11.4 | x86-64 | ✓ | **✓** Wrote a note, saved a backup to the desktop and imported it again. |
| Obtainium | 1.7.4 | ARM64 | ✓ | **?** Flutter. Went through the notes at the first start. No app was added. |
| Open Camera | 1.57 | none | ✓ | **✗** Opens and says that it may not use a camera. There is none for Android apps yet. |
| openHAB | 3.21.1 | none | ✓ | **?** Went through the introduction. It needs an own server. |
| OpenKeychain: Easy PGP | 6.0.4 | none | ✓ | **?** Opened the pages to create a key. No key was created. |
| Organic Maps・Offline Map & GPS | 2026.12.02-5-FDroid | x86-64 | ✓ | **?** Started and reported the missing connection. No map was loaded. |
| OsmAnd~ | 5.5.4 | ARM64 | ✓ | **?** Opened the welcome page with a suggested map. No map was loaded. |
| OSS Document Scanner | 2.00.3.169 | ARM64 | ✓ | **?** Opened the start page and its import menu. No document was read. |
| Pachli for Mastodon | 3.11.0 | x86-64 | ✓ | **?** Opened the sign-in page and its help. No sign-in. |
| Proton VPN (non-reproducible builds) | 5.22.38.0 | x86-64 | ✓ | **?** Opened the start page. No sign-in and no connection. |
| qBitController | 2.3.1 | x86-64 | ✓ | **?** Opened the page to add a server. No server was added. |
| Shader Editor | 2.37.0 | x86-64 | ✓ | **✓** Showed the source and the moving picture of the example at 60 frames per second. |
| SimpleX Chat | 7.1.9 | ARM64 | ✓ | **?** Opened the page to create a profile. No profile was created. |
| Tasks.org: Open-source To-Do Lists & Reminders | 15.14.2 | x86-64 | ✓ | **?** Opened the empty list of tasks. No task was added. |
| Termux | 0.119.0-beta.3 | x86-64 | ✓ | **✗** The setup stops because two of its files differ only in letter case. |
| Thunderbird: Free Your Inbox | 26.1 | x86-64 | ✓ | **?** Went from the welcome page to the page for a new account. |
| Tomato | 2.0.1 | x86-64 | ✓ | **✓** Started a timer, which counted down. |
| Tor VPN Beta | 1.10.0Beta | ARM64 | ✓ | **?** Go and Rust. Opened the welcome page. No connection was made. |
| Tower Collector | 3.0.2 | none | ✓ | **?** Opened its empty start page. There are no mobile networks. |
| TrackerControl | 2026.11.01 | x86-64 | ✓ | **?** Opened the introduction. Nothing was protected. |
| Tuner (Bill Farmer) | 1.58 | none | ✓ | **✓** Showed the note of a test tone. After the recording was refused or stopped in anyOS it heard nothing. |
| Tuner (Michael Moessner) | 10.0.0 | x86-64 | ✓ | **✓** Showed the note of a test tone. |
| Tusky | 33.1 | x86-64 | ✓ | **?** Opened the sign-in page and its help. No sign-in. |
| Tuta Mail | 373.261126.0 | x86-64 | ✓ | **?** Opened the sign-in page. No sign-in. |
| VLC | 3.7.2 | x86-64 | ✓ | **✓** Played a local video that was opened from the Finder. The sound was not checked. |
| Voice Recorder (Fossify) | 1.7.5 | x86-64 | ✓ | **✓** Recorded a test tone into the folder Documents of its storage after anyOS had asked, and listed the recording. |
| WiFiAnalyzer | 3.3.1 | none | ✓ | **?** Asks for the wireless networks in a dialog of anyOS and lists them. Tested with invented networks, not with a real adapter. Without an adapter the list stays empty and a notification says why. |
| Wikipedia | r/50625-r-2026-12-14 | x86-64 | ✓ | **?** Went through the first pages of the introduction. No article was opened. |
| Xtra | 2.61.1 | x86-64 | ✓ | **✓** Opened a live stream from the internet with its chat. |
