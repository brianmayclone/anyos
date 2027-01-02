# Modern Android apps and games

[Back to AXE](README.md) · [App compatibility](../app-compatibility.md)

F-Droid and IzzyOnDroid releases tested from 23 to 30 December 2026, with follow-up checks for Dolphin Emulator, OpenMultiMaps and AnkiDroid on 1 January 2027.
The results include test images and checks after upgrading an existing
profile to [anyOS 0.6.10009](README.md#published-versions).

257 packages were tried, 76 of them games. The selection holds well-known apps
and recently updated games. It is not a random sample.

| | Tried | Start on the Linux host |
|---|---:|---:|
| All | 257 | 247 |
| Games | 76 | 74 |
| Apps | 181 | 173 |
| Only with ARM64 code, translated | 45 | 45 |

## What the columns mean

A **?** under **Native code** means the APK libraries were not inspected.

**Starts on the Linux host** is an automatic check of the AXE runtime outside
anyOS: the app drew its window and was still running after a tap and a change
of the window size. It does not say that every function works. A **?** in this
column means the host test was not run.

**In anyOS** covers tests in a virtual machine with software graphics.
Tests used a standard account unless the entry specifies an administrator account. Most apps were tested without a network, those that loaded
something from the Internet with one. **✓** means that the app was used for
its purpose. **?** means that it opened and reacted, but its main task was not
tried. **✗** means that it did not get that far.

The nine AAC checks marked #2218 used the anyOS 0.5.7397 VM (base `8843abd6e97d`) with
software graphics and a test build of AXE with Android 14 built from source.
The local streams used generated test tones in an isolated network.
Transistor came from F-Droid.
Only Just Player and Fossify Music Player went through the APK installer in
this round. The other seven apps ran from staged APKs.

## Known limits

- The Android 14 test build lacks WebView. The rows below mark apps that
  depend on it with **✗** and retain their earlier results for comparison.
- Firefox loads pages in processes that its package does not declare as isolated.
  They have the rights of the app, on a phone as well.
- Firefox needs about 3 GB of memory for one page.
- Of the Google Play services only a part is there, through microG. Apps cannot
  sign in to Google with it yet. Push messages arrive after you allowed them.
  So far only a test app received some.
- Apps that show Google Maps get a map from OpenStreetMap instead, through
  microG and [OpenFreeMap](https://openfreemap.org). Satellite pictures and
  traffic are missing. The window of a pin stays where it is while the map moves.
- Encrypted packages and separate data files (OBB) are not supported.
- An app can record sound. anyOS asks at every recording, and the app hears
  silence until you allow it. Only the main process of an app can record.
- Apps that show the wireless networks around get them after you agreed. anyOS
  does not know the width of their channels.
- An app can use a camera that anyOS supports. anyOS asks each time the app turns
  it on. The camera appears twice, as front and as back camera, because many apps
  look for one of them. There is no zoom, flash or focus. For a video with sound
  anyOS asks for the camera and for the microphone.
- The location, contacts and the calendar are not available. A
  notification says so when an app asks. Some apps close then.
- An app can keep a file or a folder that you have opened for it, also after it
  was restarted. If you move or rename the file, you have to open it again.
- Apps for music, pictures and videos can ask for these files of yours. anyOS
  asks you once for each kind while the app runs. The app can read the files, not
  change them. Some apps look as if they had deleted one, but your file stays.
- What an app saves in its shared storage stays there. Finder does not show it.
- Notifications appear on the desktop, at most a few in a row. A click on one does
  not open the app yet.

## Games

| Name | Version | Native code | Starts on the Linux host | In anyOS |
|---|---|---|---|---|
| 2048 Open Fun Game | 1.16.4 | ? | ? | **✓** anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. After three swipes, reopening the game restored the board at move 4 with four points. The Store confirmed removal. |
| 2048 (Privacy Friendly) | 1.4.2 | none | ✓ | **✓** Played some moves with swipes and scored. |
| 21Life | 9.3.2 | ARM64 | ✓ | **?** Opened the start page with sign-in and quick game. Nothing was played. |
| 99Managers Futsal Edition | v1.0.0 | ARM64 | ✓ | **✓** Godot. Created a manager, took over a team and reached the season overview. The first start takes more than 20 seconds. |
| Album Jigsaw Puzzle | 0.5.0 | x86-64 | ✓ | **✓** Opened a folder with a picture, made a puzzle of it and moved pieces to the board with the mouse. |
| Armbat | 0.2.1 | ARM64 | ✓ | **?** Opened its empty start page. No app was added. |
| Arrow Escape: Infinite Puzzle | 1.0.16 | x86-64 | ✓ | **✓** Sent the first arrows off the board in the first level. |
| Bati: Fitness RPG | 3.1.0 | ARM64 | ✓ | **?** Named a village and went on to the questions about training. No training was entered. |
| Block Blast | 1.0.7 | x86-64 | ✓ | **✓** Placed a block in the first level and got points for it. |
| Block Sort - Reassemble Grid | 1.0.1 | x86-64 | ✓ | **✓** Turned a piece and placed it in the first level. |
| BlockDrop: Block Puzzle | 1.0.82 | x86-64 | ✓ | **✓** Placed blocks in a running game. |
| Braincup | 3.9.1 | x86-64 | ✓ | **✓** Solved the first task of the daily challenge. |
| Brixy | 1.0.0 | x86-64 | ✓ | **✓** Slid the first two blocks out of the board. |
| Brogue CE Android | 1.16.0.2 | x86-64 | ✓ | **✓** Started a game and walked through the first room. |
| Bubble Shooter | 1.0.2 | x86-64 | ✓ | **✓** Aimed with the mouse and popped a whole row. |
| Cards With Cats | 1.6.1 | x86-64 | ✓ | **✓** Passed cards to another player in a game of Hearts. |
| CBG -- Clavierhaus BackGammon | 1.0.6 | ARM64 | ✓ | **✓** Played a turn against GNU Backgammon, it answered. Opens in a wide window. |
| Chess | 10.8.0 | x86-64 | ✓ | **✓** Moved a pawn by dragging it, the computer answered. |
| Color Stack: Logic Block Sort | 1.0.0 | x86-64 | ✓ | **✓** Pushed blocks into two columns of the first level. |
| Colorgram | 1.0.5 | x86-64 | ✓ | **✓** Solved the first level. |
| Como | 3.0.1 | x86-64 | ✓ | **?** Showed the current state from the internet. Its games change Wikimedia projects, so none was played. |
| Couch & Cookies | 2.0.1 | ARM64 | ✓ | **✓** Godot. Solved the first level by drawing a line. |
| Cubit | 1.11.2 | none | ✓ | **✓** Played the first cube in 3D, free arrows left it and blocked ones bounced back. |
| Dacit | 3.0.7 | x86-64 | ✓ | **✓** Hearing training: started two recordings and answered correctly. |
| Daily Crossword | 1.0.2 | x86-64 | ✓ | **✓** Entered the first word of the daily puzzle. |
| Dima Defense ⚔️ | 1.4.1 | x86-64 | ✓ | **✓** Played the first level of the campaign: placed a figure and let a wave of monsters run. |
| Disc Tracker | 0.28.1 | ARM64 | ✓ | **✓** Added a disc, which then showed in the collection. |
| Dolphin Emulator | 2603a | x86-64 | ✓ | **?** A previous startup failure on an AVX-512 processor did not recur on guest `5647ae911dbe` with `XCR0=0xe7`. Installed the local F-Droid APK offline as a standard user. The main window showed the usage statistics prompt and closed normally. No game was loaded. |
| Dungeon Crawl Stone Soup | 0.35.0-2-g68a83ab4c3 | x86-64 | ✓ | **✓** Created a character, explored the first floor by keyboard and met two monsters. |
| Easter Eggs | 5.8.2 | x86-64 | ✓ | **?** Opened the entry of a version with its time line. No egg was started. |
| Echo Tiles - Play Your Music | 1.0.2 | x86-64 | ✓ | **✓** Flutter. Started the song and played a round, which was lost at the first tiles. |
| Endless Sky | 0.11.4-64 | ARM64 | ✓ | **✓** Created a pilot, bought and named a ship, went through a conversation, departed and steered in space. |
| Forkyz | 88 | x86-64 | ✓ | **✓** Downloaded the crosswords of the day, opened one and entered a letter. |
| GoDroid | 1.6.1 | ARM64 | ✓ | **✓** Played moves against GNU Go, which runs as an ARM64 program of its own. |
| Goose: Tap & Fly Arcade | 1.0.1 | x86-64 | ✓ | **✓** Played a round up to its end. |
| HyleX (Entropy / Hyle 7) | 1.2.0 | x86-64 | ✓ | **✓** Placed a stone in a game against the computer. |
| Idle Fantasy | 2.3.6 | x86-64 | ✓ | **✓** Created a character and sent it mining. |
| Infra Arcana | 24.0.0.2 | x86-64 | ✓ | **✓** Started a journey as a war veteran and walked a few steps by keyboard. |
| J2ME Loader | 1.9.1 | x86-64 | ✓ | **?** Opened the start page with a question for its folder. No game was loaded. |
| JustChess | 2.5 | ? | ? | **✓** anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Moved a pawn from e2 to e4. Reopening showed the start page. The Store confirmed removal. |
| King Pong | 2.0.1 | none | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — The menu works and the campaign starts, but the field with ball and rackets remains black. It draws on a canvas with `desynchronized`, which AXE cannot show yet. |
| Lichess | 0.33.1 | ARM64 | ✓ | **✓** Flutter. Installed 0.33.1 from the Store on 0.6.9436 with a personal administrator account, sound off. In the puzzle of the day a wrong first move was judged, a hint was shown and the next three moves completed the puzzle ([#2884](https://github.com/brianmayclone/anyos/issues/2884)). No account, no game against others. |
| Luanti | 5.18.1 | x86-64 | ✓ | **✓** 3D. Installed a game from the online catalogue, created a world and looked around in it. |
| Ludo | 1.0.5 | x86-64 | ✓ | **✓** Rolled the dice in a game against three computer players. |
| MA Word Maker | v2.6.13 | ARM64 | ✓ | **✓** Solved the first level by swiping over the letters. |
| Mahjong Solitaire | 1.0.8 | x86-64 | ✓ | **✓** Took a first pair of tiles away. |
| Mahjong Solitaire | 1.5.0 | x86-64 | ✓ | **✓** Removed pairs of tiles in the first level. |
| Match 3 | 1.0.18 | x86-64 | ✓ | **✓** Swapped fruits in the first level and scored. |
| Matewave: Offline Chess & AI | 2.0.0 | x86-64 | ✓ | **✓** Played a move against the computer, which answered. |
| Mindustry | 8-fdroid-160.8 | x86-64 | ✓ | **✓** 3D. Started a custom game and built a turret. |
| Minimal Primitives | 0.5.24 | none | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — 3D in a web page. Solved a level of Towers, uncovered fields of the minesweeper on a sphere and turned it with the mouse. |
| Misty Cube: Memory Path Puzzle | 1.0.1 | x86-64 | ✓ | **✓** Flutter. Moved the cube in the first level. |
| MoveAPiece: Offline Chess | 1.13.0 | x86-64 | ✓ | **✓** Played two moves against Stockfish, it answered both. |
| Nonogram | 1.0.10 | x86-64 | ✓ | **✓** Solved the first level. |
| Open Sudoku | 5.0.6 | x86-64 | ✓ | **✓** Solved a whole puzzle. In a [separate guest test](https://github.com/brianmayclone/anyos/issues/2884) on 0.6.9436, the Store installed 5.1.5 from F-Droid. The tester used a calculation aid and the on-screen keys to solve the first Basic puzzle with no mistakes. |
| OpenSGolf | 0.9.20 | x86-64 | ✓ | **✓** Bought a site for a new course and built a tee. |
| OpenTTD | 14.1.rev128 | x86-64 | ✓ | **✓** Created a map and started a game, its time runs. |
| Planes Android | 0.5.0.8 | x86-64 | ✓ | **?** Opened the sign-in page. No sign-in. |
| Pocket Foundry | 0.9.7 | ARM64 | ✓ | **?** Opened, but calls the package from the store a modified copy. It was not continued. |
| PPSSPP | v2.0 | x86-64 | ✓ | **✓** Installed a free game from the built-in store and started it. |
| Principia | 2026.12.18 | x86-64 | ✓ | **✓** 3D. Loaded a community level from the internet and moved the robot in the rain. |
| Puzzle Games | 2.0.9 | x86-64 | ✓ | **✓** Flutter. Scored in a math game. In the puzzle Slitherlink no line appeared after a click or a drag. |
| PySolFC | 3.7.0 | ARM64 | ✓ | **✓** Python 3.14. Opened a game of Klondike and turned cards of the stock. The first start unpacks the game and takes about 50 seconds, later ones about 15 seconds. |
| Queens | 1.0.12 | x86-64 | ✓ | **✓** Solved the first level. |
| Quiet Grid: Logic Puzzles | 1.17.0 | x86-64 | ✓ | **✓** Played some moves of 2048 with swipes. |
| RetroArch | 1.22.2 | x86-64 | ✓ | **✓** Loaded a core from the internet, the free game 2048, and played it with the keyboard. |
| Ruffle | 0.261214 | x86-64 | ✓ | **?** Opened the start page. No file was opened. |
| Runny: Pixel Endless Runner | 1.0.0 | x86-64 | ✓ | **✓** Played a run with music, score and coins. |
| Shikaku | 1.0.3 | x86-64 | ✓ | **✓** Solved the first level. |
| Square Chess | 1.9.0 | ARM64 | ✓ | **✓** Played the first moves against the computer. |
| SuperTuxKart | 1.4 | x86-64 | ✓ | **✓** 3D. Clicked through the menus and drove in the tutorial race with music. |
| TacticMaster | 1.0.46 | none | ✓ | **✓** Played the right first move of a chess puzzle, the computer answered. |
| TheXTech | 1.7.4.3 | x86-64 | ✓ | **?** Opened the start screen. |
| Torch Client | 0.1.16 | ARM64 | ✓ | **?** Opened. It needs game data from another company, which was not loaded. |
| Unciv | 5.0.7 | x86-64 | ✓ | **✓** Quick start in German: played a turn of a new game. |
| Water Sort | 1.0.27 | x86-64 | ✓ | **✓** Poured a first color into the empty glass. |

## Apps

| Name | Version | Native code | Starts on the Linux host | In anyOS |
|---|---|---|---|---|
| 40C3 Schedule | 2.0.1 | x86-64 | ✓ | **✓** Loaded the timetable of the congress and opened a talk. |
| 4MyTravels | 1.1.4 | ARM64 | ✓ | **✓** Created a trip, it is in the list. |
| Aegis Authenticator | 3.4.3 | x86-64 | ✓ | **✓** An earlier test created a password-protected vault and displayed a code for a test entry. On 0.6.8350 a standard user installed Aegis from the Store, reached Welcome, closed the window and removed the app through the Store. After a cold boot without external networking, the same user reinstalled Aegis from the package cache with `axe install` and reached Welcome again. |
| Agenda Tech | 1.6.0 | x86-64 | ✓ | **✓** Added an appointment, it was in the agenda. |
| AgePony | 5.4.1 | x86-64 | ✓ | **?** Created a vault with a password. Nothing was encrypted with it. |
| Agora | 2.4.1 | ARM64 | ✓ | **?** Went through the introduction to the chat. Asking a question needs a key of an AI service, which was not tried. |
| Amaze File Manager | 3.11.5 | x86-64 | ✓ | **✓** Created a folder in the shared storage of the app. |
| AndBible: Bible Study | 6.0.1295 | x86-64 | ✓ | **✓** Loaded the catalog from the internet, installed the Luther Bible of 1912 and scrolled in it. |
| AndStatus | 62.03 | none | ✓ | **?** Opened the page to add an account. No account was added. |
| AnkiDroid: Flashcards | 2.25.3 | x86-64 | ✓ | **✗** Installed the F-Droid APK offline as a standard user on 5647ae911dbe. Saved a Basic card with both sides filled in. The Default deck showed one card due. Both sides displayed “This page cannot be shown”. Show answer revealed only the rating buttons. The same happened with the updated static WebView and matching font library (#2218, #2483). An earlier WebView build allowed review. |
| AntennaPod - Podcast Player | 3.13.0 | x86-64 | ✓ | **✓** Installed from the Store on 0.6.9436 as a normal user. With the stand-in for WebView the tester searched online, opened an episode and streamed it; the position advanced, the sound was not checked. A notice takes the place of the show notes. Before, the app ended there ([#2901](https://github.com/brianmayclone/anyos/issues/2901)). An earlier build played an episode with sound. After the upgrade to 0.6.10009 on the original profile, the app stayed open. A different episode (11KM) showed Stream and Download controls and a notice in place of the show notes. Playback was not tested in this run. In a test build after 0.6.10009 the show notes of the Ubuntu Security Podcast appeared and scrolled, and their links worked. |
| App Manager | 4.1.1 | x86-64 | ✓ | **?** Listed itself, the only app that it can see, opened its menu and details. Nothing was changed. |
| ArrowLoop | 3.4.0 | ARM64 | ✓ | **✗** Remains at reading its settings. It brings a server as a separate static ARM64 program, which AXE cannot translate yet. |
| Audio Recorder | 2.6.0 | x86-64 | ✓ | **✓** anyOS 0.5.7397 VM (#2218). Saved a 13.7 s stereo AAC-LC file at 44.1 kHz and started playback. The recording was silent until the simulated microphone was allowed, then contained its 1 kHz tone. A previous test without a microphone recorded silence. In the anyOS 0.6.7943 VM under the installer’s administrator account (#2218), the App Store installed the app. It opened again after a cold start and reached the M4A settings. anyOS 0.6.7945 VM with the administrator account (#2218). Installed from the Store. With Open Camera using the simulated camera, denying line input produced 9.87 s of silence. After a cold boot, a second 9.73 s recording was silent for the first three seconds and contained the simulated 1 kHz tone on both channels after approval. Both files used stereo AAC-LC at 44.1 kHz. In a separate test, terminating the AXE host cleared the recording indicator. On restart, the app requested access again and saved a recording after approval. With a standard account on 0.6.7945 (#2556), the original Store launch showed a recording timer despite denied audio access. With Store and AXE from `43dc21cc12`, the app asked for line input and saved 11.35 s of stereo AAC-LC at 44.1 kHz. The first two seconds were silent. After approval, both channels contained the simulated 1 kHz tone. Opening the current APK from a simulated older Store layout recreated the Finder entry and allowed recording after approval. With the current launcher and an older permission list, AXE updated the list on opening. One app permission prompt preceded a separate line input request. In separate tests the Store refused an older launcher and a missing app folder. Reinstalling the same version with `axe install` repaired each entry and preserved a test file. The app opened and recorded the simulated tone in both cases. After a cold boot with the repaired launcher, the previous recording was visible. Only line input required a new decision. |
| Audio Spectrum Analyzer | 3.2 | none | ✓ | **✓** Showed a test tone of 1 kHz at 999.9 Hz. |
| Aurora Store | 4.8.6 | x86-64 | ✓ | **?** Went through the setup, restarted itself in the same window and showed its sign-in page. No sign-in. |
| Baby Dots | 1.10.0 | none | ✓ | **✓** The moving shapes appear, which is all the app is for. |
| BeatBridge | 1.0.89 | none | ✗ | **✗** Closes itself at once with a message, because AXE offers no Bluetooth to apps. |
| Binary Eye | 1.77.1 | x86-64 | ✓ | **✓** Read a QR code from the camera after anyOS had asked, and showed its text. |
| BoxingClock | 1.1.0 | x86-64 | ✓ | **✓** Started a workout, the countdown went over into the first round. The bell was not heard. |
| Breezy Weather | 6.2.3_freenet | x86-64 | ✓ | **✓** Searched for a place and showed its weather and the forecast, also after a restart. |
| Briar | 1.5.24 | x86-64 | ✓ | **?** Created an account that exists only on the computer and opened the contacts. No message was sent. |
| Caffeine Health | 3.0.0 | x86-64 | ✓ | **?** Finished the introduction and opened the overview. No drink was added yet. In a low window the first button is cut off. |
| Calculator M3 | 1.9.0 | ARM64 | ✓ | **✓** Multiplied two numbers. In the small window of a low screen the keys leave no room for the result, a larger window shows it. |
| Calendula | 3.0.0 | x86-64 | ✓ | **✗** Opened, but it shows the calendar of Android, which AXE does not have. It stops at the question for access. |
| Camera (Fossify) | 1.5.0 | x86-64 | ✓ | **✓** On the anyOS 0.6.7945 VM with Store and AXE from `409b675006` (#2556), a standard user opened Camera from the Store, Finder and the pinned Dock icon. Each launch asked for camera access. “Allow once” showed the emulated USB camera’s QR test image each time. Denying the initial app permissions in a separate Store run prevented launch. No photo or video was recorded in these runs. Before the fix the Store installed and removed Camera, but the system denied AXE camera access and the app closed without a window both with and without the emulator. On 0.5.7397 (#2218) a simulated camera and microphone produced 16.5 s of video with a 1 kHz mono AAC-LC track and 714 increasing timestamps. An earlier test also took a photo. |
| Caravella | 2.7.1 | x86-64 | ✓ | **✓** Flutter. Created a group, added an expense of 12 euros and saw the new total. |
| Catima — Loyalty Card Wallet | 2.46.1 | x86-64 | ✓ | **✓** Added a card with a number and a name. Scanned a QR code with the camera, which filled in a new card. |
| Clock You | 13.0 | ? | ? | **✓** anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Reopened the app. In a follow-up test the stopwatch ran and paused at 4.78 s. Accuracy was not measured. The settings screen switched from light to dark and back. The Store confirmed removal. |
| Cofi | 1.22.3 | x86-64 | ✓ | **✓** Started the timer of a coffee recipe, it went on to the next step by itself. |
| Constanza | 1.2.1 | x86-64 | ✓ | **✓** Added a habit, it was in the list of today. |
| Converter NOW | 4.7.0 | ? | ? | **✓** anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Converted 1 km to 1,000 m and reopened the app. Only length was tested. The Store confirmed removal. |
| Copypus | 1.8.0 | x86-64 | ✓ | **✓** Added an entry by hand, it was in the history. |
| CountAway | 1.3.0 | none | ✓ | **✓** Added an event, the list counts the days to it. |
| Cryptomator | 3.2.0 | x86-64 | ✓ | **?** Went through the welcome pages. Creating a vault needs a license or the trial, which was not started. |
| Daylight | 1.9.0 | ARM64 | ✓ | **✓** Rated the day, the entry was still there after the second start. |
| Denaro | 2.13.1 | x86-64 | ✓ | **✓** Added an account with a balance. |
| Dicio assistant | 4.2 | x86-64 | ✓ | **?** Opened the start page. Listening was not tried. |
| Dispensa | 0.1.25-fdroid | x86-64 | ✓ | **✓** Changed the number of a product in the pantry and saved it. |
| Doodle Dudette | 1.0.8 | ? | ? | **✓** anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Colored a flower red in landscape mode. Reopened and removed the app. Undo was not tested. |
| Drift | 1.2.1 | x86-64 | ✓ | **✓** Added a news feed over the network and read an entry. |
| Drink Water! | 1.5.0 | x86-64 | ✓ | **✓** Added a glass of water, the total and the list changed. |
| Drinkable | 1.61.0 | none | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Chose metric units and opened a recipe with picture and amounts. |
| Droid-ify | 0.7.8 | x86-64 | ✓ | **?** Loaded the list of apps from the internet, which took about a minute. No app was installed. |
| DuckDuckGo Privacy Browser | 5.306.0 | x86-64 | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Went through the introduction and opened two web pages. |
| Easy Diary | 1.4.363.202612220 | x86-64 | ✓ | **✓** Wrote an entry, it was still there after the second start. |
| Element Classic | 1.6.62 | x86-64 | ✓ | **?** Opened the start page and the sign-in page. No sign-in. |
| Element X - Secure Chat & Call | 26.12.0 | x86-64 | ✓ | **?** Opened the start page. No sign-in. |
| Elite Memo Pro | 1.3.0-alpha03 | x86-64 | ✓ | **✓** Wrote a note and saved it. |
| Episteme | 1.0.62-oss | ARM64 | ✓ | **✓** Opened a PDF from the folder of the user and showed its page. |
| F-Droid | 2.1.0-alpha1 | x86-64 | ✓ | **?** Loaded the list of apps from the internet and went through the first start. No app was installed. |
| FairEmail | 1.2344 | x86-64 | ✓ | **?** Opened the welcome page. No account was added. |
| Fence! | 2.31 | none | ✓ | **?** Showed its table for a round in a wide window. No result was entered. |
| Fennec F-Droid | 162.0.0 | ARM64 | ✓ | **✓** Went through the introduction, entered an address and loaded wikipedia.org. The first page takes about 20 seconds. |
| FingerList | 1.2.3 | none | ✓ | **?** Asked for the address of a finger server. None was tried. |
| Flex | 2.2.54 | ARM64 | ✓ | **✓** Flutter. Added a training set, it was still there after the second start. |
| FluxNews | 3.0.0 | x86-64 | ✓ | **?** Asks for a Miniflux server first. None was available. |
| Fossify Calendar | 1.12.2 | x86-64 | ✓ | **✓** Earlier test — Entered an event with a title, the month shows it. anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Switched from December 2026 to January 2027 and back. Reopened and removed the app. No events were created in the 0.6.7945 run. On 0.6.10007 with the first personal account, the app was installed from the Store and saved an all-day event for December 30, 2026. Clicking its title or its date opened that day with the event, and the Wednesday below opened January 6, 2027 ([#2897](https://github.com/brianmayclone/anyos/issues/2897)). After the upgrade from 0.6.9436 to 0.6.10009, clicking either the saved event title or the date opened December 30, 2026 with the event. The cell below opened January 6, 2027 without it. The original profile and installation were retained. |
| Fossify Clock | 1.6.0 | x86-64 | ✓ | **✓** A timer of four seconds ran out, and its notification appeared on the desktop. |
| Fossify Documents | 1.3.0 | x86-64 | ✓ | **✓** Created a text file with the save dialog of anyOS and wrote in it. The file has the text in anyOS, too. |
| Fossify Gallery | 1.14.3 | x86-64 | ✓ | **✓** Earlier test — Showed the pictures and videos of the user after the question of anyOS and opened one. Deleting it removed it only in the app, the file of the user stayed. anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store. Denied access to photos and videos twice. The gallery remained empty. Reopened and removed the app. Viewing and zooming were not tested in this run. |
| Fossify Music Player | 1.8.6 | x86-64 | ✓ | **✓** anyOS 0.6.8685 VM with the fix from 29 December 2026 (#2218, [#2535](https://github.com/brianmayclone/anyos/issues/2535)). Installed the APK. After refusing and later allowing access to music, the library listed an M4A and played it with sound. On 0.6.9435 a standard user installed it from the Store, and after a cold boot a song played from the library and when opened directly. Before the player has read the library once, opening a file directly closes it. |
| Fractal Forge | 1.2.2 | x86-64 | ✓ | **✓** Opened the Mandelbrot set and zoomed into it with the mouse wheel. |
| Freqcast | 3.24.0 | x86-64 | ✓ | **✗** anyOS 0.5.7397 VM (#2218, [#2536](https://github.com/brianmayclone/anyos/issues/2536)). Saved a local AAC station but reported a network error before requesting the audio in the isolated guest. An earlier online test played an Internet station. |
| GeauxWeather | 1.0.25 | none | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Searched for a city and got its current weather and the curve of the day. |
| Ghost Commander | 1.64.2b6 | none | ✓ | **✓** Went through the folders of the app and created a new one, it was still there after the second start. |
| GitNex for Forgejo and Gitea | 15.1.0 | x86-64 | ✓ | **?** Opened the sign-in page and its list of providers. No sign-in. |
| Godot Editor 3 | 3.6.3.stable | ARM64 | ✓ | **✓** Created a project, opened it in the editor and added a 3D scene. |
| Godot Engine 4 (release) | 4.7.2.stable | ARM64 | ✓ | **✓** Created a project and opened it in the 3D editor, with the Vulkan renderer. |
| Gramophone | 1.1.2 | x86-64 | ✓ | **✓** Asked for the music of the user, listed the songs with their covers and played one of them. |
| Grit | 6.5.6 | x86-64 | ✓ | **✓** Added a task, it was still there after the second start. |
| GrooveForge | 4.2.0 | x86-64 | ✓ | **✓** Flutter. Played notes on the keyboard with the mouse, they were in the recorded sound. |
| Home Assistant | 2026.11.1-minimal | x86-64 | ✓ | **?** Searched the network for a server. It needs an own server. |
| Immich | 3.4.3 | x86-64 | ✓ | **?** Flutter. Opened the settings. It needs an own server. |
| Impress Remote | 2.6.1 | none | ✓ | **?** Opened the page to add a computer. No computer was connected. |
| InterTune | 0.13.7 | x86-64 | ✓ | **?** Finished the introduction and loaded the start page with pictures. No song was played. |
| Jami | 20261208-01 | x86-64 | ✓ | **?** Opened the page to create an account. No account was created. |
| Jellyfin | 2.7.3 | x86-64 | ✓ | **?** Opened the search for servers. It needs an own server. |
| Joplin | 3.7.14 | x86-64 | ✓ | **✗** Installed from the Store on 0.6.9436 as a normal user. The app shows and edits the text of notes in a WebView, so the text of a note can be neither read nor written ([#2901](https://github.com/brianmayclone/anyos/issues/2901)). With the stand-in for WebView a new note with a title appears in the list, and a note that was opened for editing kept its text. Before, the app ended there. An earlier build with a WebView wrote a note. After the upgrade to 0.6.10009 on the original profile, the app stayed open. New note showed “Error loading page” in the editor. The test did not establish that the note body could be edited. |
| Jotdown | 3.7.0-FOSS | none | ✓ | **✓** Added a PDF from the folder of the user, it is on the shelf with its first page. |
| Just (Video) Player | 0.217 | ARM64 | ✓ | **✓** anyOS 0.5.7397 VM (#2218). Installed the APK and opened an Open Camera MP4 from Downloads. The picture moved and the capture contained its 1 kHz tone. The player declined an audio-only M4A. Seeking required dragging the slider in an earlier test. In the anyOS 0.6.7943 VM under the installer’s administrator account (#2218), the HTTPS download failed before installation. Playback could not be retested. |
| Just Delete Me | 3.6 | ARM64 | ✓ | **?** Showed its list of websites. No link was opened. |
| K-9 Mail | 26.1 | x86-64 | ✓ | **?** Went from the welcome page to adding an account. No account was added. |
| KDE Connect | 1.37.6 | x86-64 | ✓ | **?** Opened its menu. No device was paired. |
| KeePassDX Passkey Vault | 4.6.2 | x86-64 | ✓ | **✓** Created a vault on the desktop of anyOS, added an entry, and opened the vault with it again after a restart. KeePassDX Free 4.6.3 from IzzyOnDroid, installed from the Store on 0.6.9436 with a personal administrator account, network and sound off: an empty vault in Documents was created, locked and opened again ([#2884](https://github.com/brianmayclone/anyos/issues/2884)). |
| Key Mapper | 4.7.2-foss | x86-64 | ✓ | **?** Opened the list of key maps. The access it needs is not available. |
| KnightLoader | 3.2.2 | ARM64 | ✓ | **?** Opened its start page. It needs a server of its own for downloads. |
| Koler | 1.7.0 | x86-64 | ✓ | **?** Opened. It makes phone calls and shows contacts, AXE has neither. The app gets no access and says so. |
| KOReader | v2026.07.1 | ARM64 | ✓ | **✓** Turned the pages of its quick start guide. Also installed from F-Droid through the Store on 0.6.9436 with a personal administrator account, network and sound off. Its guide could be turned forward and back ([#2884](https://github.com/brianmayclone/anyos/issues/2884)). |
| LibreCrate | 0.7.0 | ARM64 | ✓ | **✓** Set a password, added a PDF to the encrypted vault and showed it. |
| LibreOffice Viewer | 26.2.7.3 | ARM64 | ✓ | **✓** Showed a text document that was opened from Finder. Version 26.8.4.1, installed from F-Droid through the Store on 0.6.9436 with a personal administrator account, network and sound off, opened a PDF file and marked a word found with its search ([#2884](https://github.com/brianmayclone/anyos/issues/2884)). |
| Librera Reader | 10.3.0-fdroid | x86-64 | ✓ | **✓** Opened the included book Alice in Wonderland and showed its first page. A double click on an FB2 book in the Finder opens it in the app. |
| LibreTorrent | 4.1.1 | x86-64 | ✓ | **?** Opened the empty list. Nothing was loaded. |
| LibreTube | 32.1 | none | ✓ | **✓** Searched for a video and played it with picture and sound. Two live streams did not play: the app got no address for them. |
| Life RPG | 1.0.1 | x86-64 | ✓ | **✓** Finished the introduction and added a task to the list. |
| LimeLog | 1.24.1 | x86-64 | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened as a guest up to the choice of the language. No training was recorded. |
| Linux Command Library | 4.9.3 | x86-64 | ✓ | **✓** Searched for a command and got the list of matches. |
| LocalSend | 1.19.1 | ARM64 | ✓ | **?** Flutter. Took over files that were shared from Finder. Nothing was sent. |
| Léon - The URL Cleaner | 76 | x86-64 | ✓ | **✓** Removed the tracking part of an address. |
| MapFlip | 1.5.6 | x86-64 | ✓ | **✓** Turned a link of Apple Maps into coordinates. |
| Markor | 2026.10.0 | none | ✓ | **✓** Created a note and wrote in it. anyOS 0.6.7945 VM (#2218), standard account. Installed and removed through the Store. Completed the introduction and saw the file list after reopening. Saved “test 7945” in QuickNote and read it back on the third app launch. The VM stayed running. |
| Mastodon | 2.13.8 | none | ✓ | **?** Loaded the list of servers from the internet. No sign-in. |
| Material Files | 1.7.5 | x86-64 | ✓ | **✓** Installed from F-Droid through the Store on 0.6.9436 with a personal administrator account. With network and audio disabled, the tester created an empty `Probe38.txt` in Documents and used **Save file** to copy it to Download. Both folders listed the file as 0 B. |
| MeteoCompare | 1.28.0 | x86-64 | ✓ | **✓** Searched a town and compared the forecasts of nine weather models. |
| Money Manager Ex | 5.6.3-release | x86-64 | ✓ | **✓** Created a database and an account and booked an expense, the balance was right after the second start. |
| mpv-android | 2026-09-17-release | x86-64 | ✓ | **✓** Played a film with sound that was opened from Finder. |
| MPx Player | 2.8.24 | ARM64 | ✓ | **?** Opened and asked for the videos of the user. Nothing was played. |
| Mullvad VPN: privacy is a universal right | 2026.14 | x86-64 | ✓ | **?** Opened the sign-in page and the settings. No connection was made. |
| MuPDF viewer | 1.28.5a | ARM64 | ✓ | **✓** Installed from [the Store on 0.6.9436](../everyday-80.md) and read a PDF chosen in the file dialog. After the [upgrade to 0.6.10009](../everyday-10009.md), Finder opened the same PDF in MuPDF and its text was visible. |
| Myne | 5.2.0 | x86-64 | ✓ | **✓** Downloaded a book from its catalog and opened it in the built-in reader. |
| Neo Store | 1.3.3 | x86-64 | ✓ | **?** Opened the setup. No app was installed. |
| NewPipe | 0.29.3 | x86-64 | ✓ | **✓** Played a live video with picture and used its controls. The Store installed 0.29.1 from F-Droid on 0.6.9436 in a personal administrator account with network and sound off. Its lists opened. Creating a channel group without a subscription showed an error message. On [0.6.10009](../everyday-10009.md), the same 0.29.1 installation kept the default resolution of 1080p across an app restart. The original 720p60 setting was restored. Playback was not tested in either 0.29.1 run ([#2884](https://github.com/brianmayclone/anyos/issues/2884)). |
| News Provider | 2.7.0 | x86-64 | ✓ | **✓** Added a news feed over the network and read an entry. |
| Nextcloud | 35.1.1 | x86-64 | ✓ | **?** Installed from F-Droid through the Store on 0.6.9436 with a personal administrator account, network and sound off. After access to videos and pictures was refused, the start page with **Log in** stayed open ([#2884](https://github.com/brianmayclone/anyos/issues/2884)). No sign-in. |
| Nextcloud Notes | 35.1.0 | x86-64 | ✓ | **?** Opened the start page. No account was added. |
| NotallyX - Quick Notes/Tasks | 7.11.4 | x86-64 | ✓ | **✓** Wrote a note, saved a backup to the desktop and imported it again. |
| Notes Tech | 3.8.0 | x86-64 | ✓ | **✓** Wrote a note, it is saved and shown. |
| Obtainium | 1.7.4 | ARM64 | ✓ | **✓** Flutter. Added an app by its GitHub address; the current version and its packages were shown. Installing with it was not completed. |
| Office Break | 0.10.0 | x86-64 | ✓ | **✓** Chose the kind of breaks and started the timer. |
| Offline Currency Converter | 0.8.4 | x86-64 | ✓ | **✓** Loaded current rates and converted 25 dollars into euros. |
| OpenCalc | 3.2.0 | ? | ? | **✓** anyOS 0.6.7945 VM (#2218), standard account. Installed from the Store, typed 12 + 30 and got 42. Reopened with an empty input field. The Store confirmed removal and showed Get again. On 0.6.8350 the administrator installed OpenCalc from the Store. The first launch timed out at the unanswered permission prompt. After a cold boot offline, the administrator opened it from the Store, allowed access, got 42 for 12 + 30 and closed the window normally. |
| Open Camera | 1.57, 1.57.1 | none | ✓ | **✓** anyOS 0.5.7397 VM (#2218). Version 1.57 recorded 10.6 s of video with a simulated camera and microphone. The mono AAC-LC track contained the 1 kHz tone after permission and had 455 increasing timestamps. A previous test also took a photo. anyOS 0.6.7945 VM with the administrator account (#2218). Installed version 1.57.1 from a local APK and allowed the simulated camera. The preview opened. With both apps running, anyOS asked separately for Audio Recorder’s line input. Video recording was not tested on this build. The Linux host result covers 1.57 only. |
| Open Keep | 6.6.0 | x86-64 | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Wrote a note, it was still there after the second start. |
| openHAB | 3.21.1 | none | ✓ | **?** Went through the introduction. It needs an own server. |
| OpenMultiMaps | 1.3.0 | ? | ? | **✗** On offline guest `5647ae911dbe`, a standard user installed the local F-Droid APK. After **Cancel** at the location prompt, the map button opened a menu that included **Regional maps**. The map area showed a WebView error. The window closed normally. On 0.6.7945, the Store installation closed before showing a map in two guests. The Store confirmed removal on a second attempt (#2218). |
| OpenKeychain: Easy PGP | 6.0.4 | none | ✓ | **✓** Created a key for a test person. |
| Organic Maps・Offline Map & GPS | 2026.12.02-5-FDroid | x86-64 | ✓ | **✓** Downloaded the world map, moved and enlarged it and opened the details of a country. In a [separate guest test](https://github.com/brianmayclone/anyos/issues/2884) on 0.6.9436, the Store installed 2026.12.23-1-FDroid. With location services disabled, the tester zoomed the world map, saved a point in Madagascar and reopened it from My Places. |
| OsmAnd~ | 5.5.4 | ARM64 | ✓ | **✓** Loaded the detailed map of Liechtenstein and showed a place in Vaduz. |
| OSS Document Scanner | 2.00.3.169 | ARM64 | ✓ | **✓** Found the sheet in a photo, straightened and cut it out. |
| Pachli for Mastodon | 3.11.0 | x86-64 | ✓ | **?** Opened the sign-in page and its help. No sign-in. |
| PaperCraft | 0.14.4 | ARM64 | ✓ | **✓** Created a notebook, opened it after a new start and drew a line with the mouse. |
| PeerTube | 3.1.0 | x86-64 | ✓ | **✓** Flutter. Listed platforms and played a video with picture and sound. The picture needs AXE from 28 December 2026 and was checked with software drawing and with a virtual graphics card. |
| PennyWise | 2.29.0 | ARM64 | ✓ | **✓** Booked an expense by hand, it was still there after the second start. It cannot read bank messages, AXE has no SMS. |
| Photok | 3.12.0 | x86-64 | ✓ | **✓** Created a safe with a test password, unlocked it after the second start, imported a picture and showed it. |
| PilcrowMD | 1.1.7 | x86-64 | ✓ | **✓** Wrote a Markdown file, showed it formatted and saved it to the folder of the user. |
| PipePipe | 5.7.1 | ARM64 | ✓ | **✓** Showed the suggestions and played a live stream. |
| Plees Tracker | 26.8.3 | none | ✓ | **✓** Started and stopped a sleep, it appears in the list. |
| Pocket Prose | 0.3 | x86-64 | ✓ | **✓** Chose a folder of anyOS and wrote a text, the file was in the folder afterwards. |
| PriceGrab | 0.1.17 | x86-64 | ✓ | **✓** Compared two offers and got the cheaper one per kilogram. |
| Proton VPN (non-reproducible builds) | 5.22.38.0 | x86-64 | ✓ | **?** Opened the start page. No sign-in and no connection. |
| qBitController | 2.3.1 | x86-64 | ✓ | **?** Opened the page to add a server. No server was added. |
| RapidSplit | 4.2.4 | none | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Web page. Loaded the example tour, looked at its stages, the cost of each car and who pays whom. |
| Remember | 1.32.0 | x86-64 | ✓ | **✓** Wrote a note, it was still there after the second start. |
| Rowtine | 1.5.3 | x86-64 | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Chose a folder, followed the example instructions, ticked off a row and started the timer. |
| S File Encryptor | 3.2.1 | x86-64 | ✓ | **?** Confirmed its notice and opened the main page. No file was encrypted. |
| ScoreHub | 1.22.0 | none | ✓ | **?** Listed its games and opened one. No game was scored. |
| Scottish Tides | 0.1.10 | x86-64 | ✓ | **✓** Showed the tides of a harbour for the day. |
| Shader Editor | 2.37.0 | x86-64 | ✓ | **✓** Showed the source and the moving picture of the example at 60 frames per second. |
| Simple Text Editor | 1.31.5 | none | ✓ | **✓** Wrote a text and saved it through the file dialog of anyOS. |
| SimpleX Chat | 7.1.9 | ARM64 | ✓ | **?** Opened the page to create a profile. No profile was created. |
| Sleep Noise | 1.2.0 | x86-64 | ✓ | **✓** Played a noise, it was in the recorded sound. Stopped it. |
| SportWetter | 0.9.1 | x86-64 | ✓ | **✓** Searched for a city, it showed warnings and a rating for running. |
| Suntimes Calendars | 0.7.1 | none | ✓ | **?** Opened. It is an addition to the app Suntimes, which was not installed. |
| SynSound | 1.0.10 | none | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened the equalizer page. No sound was recorded or changed. |
| Tasks.org: Open-source To-Do Lists & Reminders | 15.14.2 | x86-64 | ✓ | **✓** Added a task, the list shows it. |
| Termux | 0.119.0-beta.3 | x86-64 | ✓ | **✓** The setup completes and the command line works: listed files, wrote and read one, which was still there after a restart of the app. No package was installed. |
| Thenfold | 0.0.16-alpha.2 | none | ✓ | **✓** Wrote a diary entry, it was still there after the second start. |
| Thirukural Daily | 1.3.1 | none | ✓ | **✓** Showed the verse of the day in Tamil script. |
| Thunderbird: Free Your Inbox | 26.1 | x86-64 | ✓ | **?** Installed from F-Droid through the Store on 0.6.9436 with a personal administrator account, network and sound off. **Get started** led to the page for adding an account ([#2884](https://github.com/brianmayclone/anyos/issues/2884)). No sign-in. |
| Time Tracking | 1.7.0 | ARM64 | ✓ | **✓** Checked in for work, the day shows the time. |
| Tomato | 2.0.1 | x86-64 | ✓ | **✓** Started a timer, which counted down. |
| Tor VPN Beta | 1.10.0Beta | ARM64 | ✓ | **?** Go and Rust. Opened the welcome page. No connection was made. |
| Tower Collector | 3.0.2 | none | ✓ | **?** Opened its empty start page. There are no mobile networks. |
| TrackerControl | 2026.11.01 | x86-64 | ✓ | **?** Opened the introduction. Nothing was protected. |
| Transistor | 4.3.11 | none | ? | **✓** anyOS 0.5.7397 VM (#2218). Saved a local live AAC station and played it again after restarting the app. Android’s decoder ran both times. The capture confirmed 440 Hz on the left and 880 Hz on the right. |
| TuneFriend | 2.49 | none | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Asks for a music server first. None was available. |
| Tuner (Bill Farmer) | 1.58 | none | ✓ | **✓** Showed the note of a test tone. After the recording was refused or stopped in anyOS it heard nothing. |
| Tuner (Michael Moessner) | 10.0.0 | x86-64 | ✓ | **✓** Showed the note of a test tone. |
| Tusky | 33.1 | x86-64 | ✓ | **?** Opened the sign-in page and its help. No sign-in. |
| Tuta Mail | 373.261126.0 | x86-64 | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened the sign-in page. No sign-in. |
| Twig | 1.19.1 | x86-64 | ✓ | **?** Showed the folders of the app memory. It is not clear if a new folder was made. |
| VLC | 3.7.2 | x86-64 | ✓ | **✓** anyOS 0.5.7397 VM (#2218). Played a local live AAC stream with its own decoder. The captured left and right tones were distinct. A previous test opened a video from Finder without checking its sound. anyOS 0.6.7945 VM (#2218), standard account. Installed and removed through the Store. The empty video library reopened after skipping the introduction. Two MP4 files contained identical H.264 packets, one with a silent AAC track and one remuxed without audio ([#2566](https://github.com/brianmayclone/anyos/issues/2566)). Both played offline via `axe open-with`, with matching video at frames 53, 98 and 143. Each guest file matched its HTTP source byte for byte. Via More → Streams over HTTP, the clip with AAC paused at frame 132 for three seconds and resumed to frame 177. The video-only file returned HTTP 206 but reached EOF before the player activity opened. Only the stream list appeared. Another video-only clip also showed no picture over HTTP. Both paired HTTP runs initially logged disabled video. The source and launch method differed between local and HTTP tests, so the cause remains open. In a separate run, selecting Landscape resized the player from 420×629 to 984×553 during playback. The picture stayed at frame 138 during a three-second pause and advanced to frame 182 after resuming. Sensor rotation and audio output were not tested. On 0.6.8350 (standard account), the same HTTP pair reproduced #2566. Both requests returned 206. Without audio, VLC reached EOF before VideoPlayerActivity and stayed on the stream list. With silent AAC, VLC used avcodec and gles2. The picture had visible block artifacts. Two screenshots saved 4.44 seconds apart during the pause were identical. The picture changed after playback resumed. With local files via `axe open-with`, both clips played using avcodec and gles2. The video-only clip showed frames 45 and 96 after a black first screenshot. The clip with silent AAC showed frames 53, 98 and 142. Both guest files matched their HTTP sources byte for byte. The two tests used different launch paths, so the cause remains open. Audio output was not checked. |
| Voice Recorder (Fossify) | 1.7.5 | x86-64 | ✓ | **✓** anyOS 0.5.7397 VM (#2218). Saved a 15 s mono AAC-LC file at 48 kHz in Documents, listed it and played it to the end. The simulated microphone tone began after permission. |
| WiFiAnalyzer | 3.3.1 | none | ✓ | **?** Asks for the wireless networks in a dialog of anyOS and lists them. Tested with invented networks, not with a real adapter. Without an adapter the list stays empty and a notification says why. |
| Wikipedia | r/50625-r-2026-12-14 | x86-64 | ✓ | **✗** Installed from the Store on 0.6.9436 as a normal user. Without a WebView, articles are missing ([#2901](https://github.com/brianmayclone/anyos/issues/2901)). With the stand-in for WebView the article of the day opens with its picture, its bars and a notice in place of the text, and the app stays open. Before, it ended there. An earlier build with a WebView opened and scrolled an article with pictures. After the upgrade to 0.6.10009 on the original profile, the app stayed open. The Berlin search result opened with a photo and a notice in place of the article text. |
| Word Hunter Pocket | 1.2.7 | ARM64 | ✓ | **✗** Requires WebView, which the Android 14 test build lacks (#2218). Earlier test with WebView — Opened a German book and looked at a word in it. The first page takes about ten seconds. |
| XFiles | 1.8.0 | x86-64 | ✓ | **✓** Created a folder, searched for a file and went through the storage. |
| Xtra | 2.61.1 | x86-64 | ✓ | **✓** Opened a live stream from the internet with its chat. |
| Yumi Co. Radio | 1.1.2312 | x86-64 | ✓ | **✓** Played the station and changed the sound with the equalizer. Needs AXE from 28 December 2026, it crashed at random before. |
| Z2Term | 1.2.144 | ARM64 | ✓ | **✓** Ran commands and pipes in the shell of Android, wrote a file and read it again. Its download of a Linux system was not tried. |
| Zazen Meditation Timer | 3.2.5 | none | ✓ | **✓** Started a meditation, the bell was in the recorded sound. |
