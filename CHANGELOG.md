# Changelog

Downloads and checksums are on the [releases page](https://github.com/brianmayclone/anyos/releases).

## Next version

### Network

- With MediaTek's Windows driver for the MT7921 and MT7922, Wi-Fi connects to WPA2 networks. Before, the driver dropped every packet of anyOS, so each login ended with a timeout. Checked with modelled cards only, not with a real card. (#1898)

### Devices

- A device whose driver did not run stays in System Update with the reason when the page is opened again. Before, the page said that everything is up to date. (#3118)

### Android

- Linux and Android programs can make files whose names differ only in capital and small letters, also in the same folder. The setup of Termux stopped there and now completes. (#2218)

### Forger

- New free worlds have up to three places where a hamlet can grow into a big city. With electricity it gets houses of brick, offices and towers of up to 30 storeys with stairs, lifts and furnished rooms. Streets have trees and lamps, cross rivers and railways, and run out into the land. What you have built stays as it is. (#2303)
- Every free world has a small town at the ford of a river, not far from the start. Its square with the hall and the bell tower stays where it is, while the houses go from a time of pioneers through five ages to one yet to come. Families live there and stay in their houses. Older worlds get it where nobody has changed anything. (#2303)
- Large spiders turn and go straight into a gap of one block. Before, head and abdomen stuck in the walls beside it. (#2303)
- Drops of rain no longer stand on panes inside a house, only on those the rain can reach. (#2303)
- With a strong card for 3D, cliffs have dark stains of water, threads run down there in the rain, and bare soil turns to slick mud. Belongs to "Deep colours". (#2303)
- The page "Effects" of the settings has two columns, fits into small windows and says again what each effect does. (#2303)
- People and animals stay dry below a roof. Whoever swims or comes in from the rain has wet hair and clothes, which dry slowly. (#2303)

### Linux programs

- Linux programs keep files apart whose names differ only in upper and lower case. Before, making `index.html` beside `Index.html` wrote over the first file. Other programs see the second one with an addition to its name. In folders that others may write to, such as `/tmp`, the second name is refused instead. (#2410)

## 0.7.12626 (2027-01-02)

Focus: Stabilize.

### Desktop

- Earlier versions of your files: when a program saves over a file in your home folder, anyOS keeps the previous content, for up to 30 days. Open the properties of the file in Finder and choose "Versions" to look at one, restore it or save it as a copy. Not for files over 1 GB, databases, caches and disks of virtual machines. Checked in virtual machines only. (#3203)
- The versions count as free space. They normally take at most a tenth of the disk, and the oldest go first when space runs short. This is on by default; "Keep earlier versions of files" on the page "General" of Settings turns it off. (#3203)
- Notebooks of the IdeaPad family: the key for the microphone is no longer taken for the key for favourites, and the key for the radio is recognized. Checked with a model of the firmware only. (#3074)
- System Update no longer says that all is up to date while a device in its list has no driver that runs. A Wi-Fi card has the picture of one there. (#3118)
- Finder shows the destination when it asks for approval to copy into shared folders. A single item is named when its path fits. Approval lasts through the transfer, and Finder distinguishes an unanswered question from a cancellation. (#2813, #3199)
- A program in full screen no longer hides the windows on other displays. (#3215)
- The Display page shows the real size and scale again after a change that was taken back because a display changed meanwhile. (#3182)
- Device Manager no longer scrolls sideways at 200 % on a small screen, and numbers displays that have no name of their own. (#2261)

### anyPresenter

- anyPresenter has transitions between slides and animations for shapes. With a second display the slides are shown there, and the first one has a view for the speaker with the next slide, notes and a clock. (#3215)
- The mouse works in the show of anyPresenter: a click or the wheel turns the slides, and moving it shows the pointer. Until now only the keys did. (#3215)
- Long lines in the notes of anyPresenter go on in the next line instead of being cut off. (#3215)

### Installation and updates

- A computer whose only graphics card is from NVIDIA or AMD is offered the driver of the maker in System Update, if Microsoft has one for it. That is so for most cards up to GeForce RTX 40 and Radeon RX 7000. For newer ones that were bought alone, Device Manager takes the package out of a folder. Until now anyOS took such a card for complete because it shows the picture of the firmware, without 3D. The driver comes only with a click on it, never with "Install all" and never by itself. If it cannot start, the computer restarts with its standard display and does not try it again. Device Manager says so as well. Cards of Intel follow later. Checked with models of both cards. (#3105)
- System Update and Device Manager find graphics drivers that the maker has packed a second time inside the package, such as NVIDIA's for the Quadro P520. Until now they said that there was no suitable driver. Checked with the package of Microsoft and a model of the card, not on the computer itself yet. (#3105)
- At startup, anyOS clears unfinished system driver downloads left by the previous session. Installed drivers and personal downloads stay in place. (#3276)
- System Update no longer offers drivers for Intel's arithmetic unit for speech (GMM and GNA) and for the host part of the Thunderbolt chip JHL6240. They could not start, and anyOS has no work for them. (#2034)

### Forger

- Water fades at natural banks above and below sea level. Distant shores keep their shallow edges, and ripples meet across large and small water surfaces. (#3080)
- The edge of lakes and rivers follows the real shape of the ground, also when the level sinks in a dry summer. Water gets clear towards the sand, and foam runs along the shore in one line instead of starting anew at every block. (#2303)
- Blocks and banks as high as the water are no longer covered with white squares of foam. Only a narrow line of it runs around them. (#2303)
- Water no longer disappears after a while when creatures are in view. It was only missing in the picture, worlds are not damaged. (#2303)
- With a strong card for 3D, nature has more depth: hills stand behind one another and get bluer with the distance, crowns of trees are darker inside, water is clear close by and a mirror further away, and meadows have dry and moist places with a green of their own. The page "Effects" of the settings turns this off. Compared with the old pictures on a processor only, not on a graphics card yet. (#2303)
- With a strong card for 3D, clouds tower in the sky, bright on the side of the sun and grey below, and glow in the evening. The page "Effects" of the settings turns them off together with their shadows. (#2303)
- The page "Display" of the settings also has the size of the menus. By itself it grows with the height of the window, so they stay readable in 5K. (#2303)

### Linux programs

- With a newer Mesa (23.3 or later) in the Linux folder, OpenGL programs can use the graphics card. Before, the processor drew them. Checked in a virtual machine with Mesa 25.0.7, not with a real card. (#3105)

### Mac programs

- OBS Studio no longer stops after its first page on a computer without a sound card. Mac programs then have a silent output, "No Sound Device". (#2979)

### anyPage

- Saving a text a second time writes the same file again. Before, an OpenDocument text (ODT) could get other list signs, other letters or frames instead of pictures, mostly after it had been opened in one format and saved in another. (#3108)
- A page break at the very start of a text, for an empty first page, stays in ODT files. Files no longer grow each time they are saved. Notes inside of comments, which ODT cannot hold, are named before saving. (#3108)

### Windows programs

- OBS Studio, Inkscape and other programs start again. Programs were ended at their start if they name a library of Windows that anyOS does not have, even if they never use it. (#3282, #3283)
- The Open dialog now accepts long file type labels, including the list of media formats in VLC. (#3226)
- PowerShell 7 starts again, also in the terminal of Visual Studio Code. It stopped because a function was missing in `wldp.dll`. (#3279)
- Visual Studio Code starts again. It stopped at once because memory that it gave back through `VirtualAlloc2` was refused. This concerns every program that is built on Chromium in the same way. (#3278)
- 64-bit Windows Forms programs show drop-down lists, buttons and text fields that they create before the page around them. KeePass lacked the lists in its database settings. (#3202)
- Windows Installer packages whose components bring the same file to one folder can be installed. Packages for a single user often do this, as they use one folder for everything (#3054).
- Setups that write the name of a setting for an MSI package in small letters no longer stop with error 1639. (#2815)
- When a program excludes an area from drawing with `ExcludeClipRect`, focus outlines, frames, fills and bitmap copies now leave that area untouched. (#3263, #3264, #3265)

### Network

- **Wi-Fi that works keeps its driver.** System Update no longer replaces it, also not with "install all". A new Wi-Fi driver that somebody chooses is on trial: if it does not connect to a known network within a minute, or gets no address, the former driver returns by itself and that version is not offered again. This also helps computers on which an update up to 0.7.12302 replaced a working driver, if the former package is still there. Checked with simulated drivers only. (#1898)
- A Windows driver of a network or Wi-Fi card that hangs as it starts no longer stops the whole computer at its start. (#1898)
- With a Windows driver, Wi-Fi connects to networks that offer WPA2 and WPA3 together or protected management frames. Before, Intel's driver turned on this protection by itself and anyOS ended the connection, although the network was found. Checked with a simulated Intel 9260 only, not with a real card. (#1898)
- With Windows drivers such as those of MediaTek, which refuse settings while the radio is still being switched on, the first message of a WPA2 login is no longer lost. Checked with a simulated driver only, not with a real card. (#1898)
- Windows drivers that keep the networks they find until they are asked, such as those of MediaTek, now have them in the list of networks. Checked with a modelled card only. (#1898)

### Graphics

- The second graphics card of a notebook has no outputs of its own. Its Windows driver now stays if it refuses to list them. Before, anyOS stopped the card again. Checked with a modelled card. (#3105)

### Devices

- System Update and the search for new devices name every device from the start, for example "Intel Wi-Fi 6 AX201", not only once its driver is loaded. A device that gets no driver says why, and the log has the reason for every package. (#3118)

## 0.7.12302 (2027-01-02)

### Network

- **The network no longer stops until a restart.** If a program ended just while the kernel handed out received data in its name, nothing but address lookups arrived afterwards: pages did not load, updates stopped and `dhcp` got no answer. This could happen with every network card and driver. Another thread now takes over, and `dmesg` says so.
- With a MediaTek MT7921 Wi-Fi card and its Windows driver, anyOS no longer stops when the driver asks the computer's firmware for a setting. Checked with a simulated card only, not with a real one. (#1898)
- For Broadcom Wi-Fi cards, anyOS now takes a Windows driver of a kind that it can run. Before, it took the newest package from Microsoft, which never started. Checked with the packages only, not with a real card. (#1898)
- Windows drivers for older Wi-Fi cards such as Atheros AR9485 can now run. They scan and join open and WPA2 networks. Checked with a simulated driver only, not with a real card. (#1898)

### Sign-in

- After a visit to the rescue account, the sign-in screen remembers the last personal account on computers with several users. (#3134)

### Displays

- On computers with two graphics cards, Settings > Display offers "Power saving" and "Performance" beside the automatic choice. Settings > Apps > Details chooses for one program, and what it starts follows. Both count for programs that you open from then on, without a restart. Checked with simulated cards only. (#1959)
- Two displays of the same model keep their own settings when one of them is unplugged and connected again. Display settings that you try out are saved only after "Keep". "Revert", the end of the countdown or a power failure leave the saved settings as they were. (#3122)

### Desktop

- The Windows key works on USB keyboards, alone for the apps and in shortcuts such as Windows+L. (#3074)
- Pasting a long line into a Windows text field with a character limit no longer slows down the window. (#3194)
- The touchpad key of notebooks switches the touchpad off and on, and the screen shows which. This works for touchpads on I²C, most of those since about 2016. After a restart the touchpad is on. Checked with emulated touchpads only. (#3074)
- What you type right after a program has ended arrives in the window that comes to the front. Before, the first letters could be lost, above all after Windows programs. If a program ends while you are typing in it, what follows is dropped until you pause for 0.6 seconds, so that the rest of a word does not end up in another window. (#3184)
- Two programs can paste at the same time even when one asks for more text or a different format. (#3136)
- The Finder unpacks ZIP files: double-click one, or choose “Unpack” in its menu. The files appear in a new folder beside it, nothing that is there is overwritten. Archives above 256 MB can be read too (#3112).
- In a narrow Settings window, the picture for the dark design stays inside its card on the Display page and continues below the light one. (#3103)
- The Finder counts files and folders in correct Polish: “2 elementy”, “5 elementów” (#3063).
- A new name for the computer is saved and stays after a restart. Settings asks an administrator first and says so when a name is not possible. `hostname` prints the real name (#3110).
- While you drag a window to the edge of a screen, a pane shows the place it will get. The top edge maximizes it, the corners give it a quarter of the screen. (#2179)
- A minimized window shrinks into the icon of its program in the Dock and comes back from there, also without a 3D card. (#2179)
- The button for another display shows the same number as the settings. (#2183)
- Scrolling at a scaling above 100 % leaves no torn lines behind. (#2183)
- The print dialog shows the whole state of the printer in every language. (#2183)
- With two screens, the title of the calculator is no longer cut off. (#2183)
- A window that is dragged when a question for a password comes up no longer sticks to the pointer afterwards. (#2183)
- An open Finder window draws its symbols anew when the scaling changes. (#2183)
- Remote Driver Assistance has a name in every language. (#2034)
- Menus and lists fade in. Windows also fade with two displays. (#2179)
- A window dropped at the right side of a second display stays there and no longer jumps to the first one. (#2183)
- In file dialogs the desktop has its own symbol, also when the dialog opens there. (#2183)
- The Network page in Settings follows changes while it is open: a new connection, its address and new networks in range appear within a second. (#2555)

### Files

- A program that reserves space for a large file, such as a download or a database, no longer freezes the desktop until the whole space is filled with zeros. (#2283)
- Files from other systems whose end was reserved but never written show zeros there instead of old content of the disk. (#2283)

### Graphics drivers

- Mac programs using Metal now release an unsuitable Vulkan device before switching to software rendering. (#2324)
- Programs that ask specifically for a graphics card can now use their own fallback when the Windows Vulkan driver reports only a single CPU device. General Vulkan requests still work with that driver. (#3105)
- Direct3D 11 on 64-bit Windows now picks the first registered Vulkan graphics adapter even when a processor comes first in the Vulkan list. Existing devices keep their adapter identity. (#2446)
- When Device Manager looks for a driver at Microsoft, the question for an administrator says so and no longer speaks of installing. The notices about an incomplete update and damaged settings are shorter, so that nothing is cut off. (#3105)
- Windows drivers for disks and network cards keep their speed while programs compute. Before, a disk could be more than ten times slower then. (#3105)
- anyOS stores the Windows drivers of graphics cards, from the maker's package or from Microsoft, and checks their signatures. The display changes to such a driver while anyOS runs, and your windows stay open. A new driver starts right away. The first time, anyOS asks whether you can see the picture; if somebody uses the computer and does not answer within 20 seconds, it restarts with the previous display. The question and this restart were checked in virtual machines only. Settings then names the driver and can try it again. Device Manager switches a driver off. A driver that does not work is reset, and anyOS goes back to its standard display, at the latest at the next start. (#3105)
- Device Manager, Settings, About anyOS and Activity Monitor name the manufacturer's driver and its version, and count the work that the card itself has reported as finished. As long as it has finished nothing, they say so. (#3105)
- With a manufacturer's Windows driver, the desktop takes the resolution that fits the monitor, and new pictures appear in step with it. (#3105)
- Windows and Linux programs whose window is slightly larger than the screen are shown as full screen, without the menu bar and the Dock. (#3105)
- With a manufacturer's Windows driver, a program is no longer ended when it gives back memory that its graphics card was still about to use. (#3105)
- With a manufacturer's Windows driver, the desktop no longer waits up to a second when a program ends. If the card is late for a moment, the last picture stays instead of a half-drawn one. (#3105, #3129)
- AMD's Windows driver draws for Windows, Linux and macOS programs on a real card, the graphics of a Ryzen processor. Checked for 18 minutes in a virtual machine and without a monitor at the card; other AMD cards have not been tried. Forger runs at 15 to 17 pictures per second there. (#3105)
- If a graphics card hangs and its Windows driver brings it back, the desktop returns to the card by itself and your windows stay open. Before, the driver was stopped and started anew. So far only tested with a model of an AMD card. (#3105)
- Programs are offered ray tracing only if the graphics driver really provides it. Before, Direct3D 12 programs could find no graphics card because of it. (#3105)
- Install Preparation shows the graphics cards of this computer and puts the Windows driver that you choose into the install image. It gets the driver from Microsoft and checks its signature. This needs an anyOS newer than 0.7.10701. On macOS it finds no cards, and on Windows it has not been tried on a real computer. (#3105)

### anyOS Studio

- After tool installation, New Project no longer asks you to install the same tools again. (#3213)

### anyPage

- anyPage is a new word processor with real pages: margins, page header and footer, page numbers, styles, lists, tables, pictures and footnotes, with an inspector that follows what is selected. It opens and saves Word documents (DOCX), OpenDocument texts (ODT), RTF and text files, opens older Word documents (DOC), opens and changes PDF files, and exports documents as PDF. Parts of a file that it cannot keep are named before it saves. (#3108)
- Copy and paste between anyPage, anyCal and other programs that copy with formatting keeps letters, lists, tables and pictures. (#3108)
- The column on the left shows the headings of a text as well as its pages. A click goes to one. (#3108)
- Insert a table from anyCal into a text. A double click opens it in anyCal, and what you save there appears in the text. (#3108, #3109)
- PDF files: page overview, zoom and search, select and copy text. Add text, highlights, underlines, drawings, shapes, pictures, notes and a signature, and move, change or delete them later, with undo. (#3093)
- PDF files: move, rotate, insert and delete pages, add the pages of another PDF, or save some pages as a new file. Fill in forms with text, tick boxes and choices. Correct a line of the page itself: choose a word and press Enter. (#3093)
- Saving a PDF file appends your changes, so the rest of the file stays as it was. anyPage warns before you change a signed file. (#3093)
- A double click on DOCX, DOC, ODT, RTF, Pages and PDF files opens anyPage. Settings can choose another program. (#3108)

### anyPresenter

- anyPresenter is new: a program that makes and shows presentations, with six templates, text, shapes, pictures, notes and guides that line things up. The show fills the display and follows keys and mouse. (#3215)
- It opens and saves PPTX files. What a file would lose is named before saving. Slides can be printed and saved as PDF. After a crash, it offers the changes that were not saved yet. (#3215)

### Colors

- Color fields and the window with colors can be used with the keyboard: Tab, arrow keys, Space and Enter. (#3094)

### PDF and printing

- Emoji are in color in PDF files and on paper, instead of a black box, and can be copied from PDF files of anyPage. Chinese and Japanese characters are no longer missing there. (#3094)

### Notepad

- Text files from Windows show their umlauts and other special letters, and UTF-16 files can be read. Saving keeps the encoding and the line ends of the file. The status bar names the encoding. (#3094)
- Notepad no longer opens files that are not text, because saving would damage them. A file that it may not read is no longer shown as an empty text. (#3094)

### anyCal

- anyCal is new: a program for tables, with formulas, several sheets, number formats, sorting, filters, frozen rows and columns, charts and printing. (#3109)
- It opens XLSX, ODS, CSV and XLS files and saves XLSX, ODS and CSV. What a kind of file cannot hold is named before saving. Macros are kept in XLSM files, but never run. (#3109)
- A formula that anyCal does not know keeps the result of the file and is marked, instead of showing a wrong number. (#3109)
- Pivot tables sum up a table by its columns. They can be created, changed and updated, and anyCal says when they are out of date. XLSX and ODS files keep them. (#3109)
- Pictures can be inserted, moved, sized, copied and printed. (#3109)
- Colors that follow the values, such as red for everything below zero, can be created, changed and deleted. (#3109)
- Charts can be columns, bars, lines, areas, circles, rings, points and nets. (#3109)
- Numbers files open as a new workbook with the last results of their formulas. Their charts are not shown. (#3109)
- Workbooks that repeat circles of formulas keep this setting and their last results, marked as not calculated again. Workbooks that calculate with the numbers as shown do so in anyCal too. (#3109)
- Not in anyCal yet: pivot tables with filters or groups of dates show only their last results. Pictures cannot be turned or cut. Old XLS files and Numbers files can be opened, but not saved in their own format. (#3109)

### Printing

- Text in PDF files that are saved from the print dialog can be searched, selected and copied. This holds for text files, mails, tables and websites. Text that a website covers, for example with a black bar, is not in the file. (#3111)

### Kernel

- On exFAT volumes with room for rename records, anyOS finishes interrupted renames at mount so deleting one name cannot damage the other file. (#2445)

- A download that begins right after waking up waits for the network address. Before, it could hang for good. (#2713)
- After waking up or plugging in a cable, the network address is there sooner if the router or switch needs a moment. (#2713)
- The kernel's log no longer holds up programs while it goes out to a serial port. Much of it could stop the desktop for almost half a second, in virtual machines above all. (#3169)
- A program that asks for the current folder with too little room gets an error instead of the beginning of the path, which could name another folder. `pwd`, `tar`, `ftp` and others now have room for the longest folder (#2441).

### New games

- Solitaire: Klondike with one or three cards to draw, only games that can be won if you like, undo without limit, hints and statistics. (#3091)
- Sudoku: four levels, every puzzle with exactly one solution, notes, and hints that explain the reason. (#3092)

### Event Viewer

- The Event Viewer is new: it sorts the messages of the computer by source, shows crashes in a list of their own and says in plain words what a message means. The original text is one click away. (#3095)
- New messages appear by themselves. You can pause the list, jump to the newest message, and choose a time, a level or one program. Equal messages in a row become one with their number. (#3095)
- Copy a crash as a readable report, or export messages as text or JSON. Before the export, a note says that logs can contain personal details. (#3095)

### Terminal

- Linux programs can set the owner, group and permissions of a virtual terminal through its /dev/pts path. (#2433)
- Terminal now sends interactive here documents through the usual redirects and pipelines. For example, `cat << E | cat > note.txt` saves the lines before the closing `E`. (#3138)
- A command works in the folder that its prompt shows. With several tabs or panes, or after a restart, it could work in another one. (#3133)
- In `sleep 5 & echo ready`, Terminal starts the timer in the background and prints `ready` immediately. A final `&` starts the second program in the background too. (#3140)
- `open https://...` opens the page in the browser that you chose. (#3099)

### Device Manager

- To look for a driver at Microsoft needs no password any more. Only the installation asks for an administrator, so there is one question instead of two. (#3118)
- Two driver installations at the same time no longer get in each other's way: the second one waits for a moment or says that another one is running. Messages name a full disk, and say when a device may not work until a restart after its driver is removed. (#3118)
- Installing a driver from a folder and removing it asks for the password of an administrator instead of refusing. The question warns of a driver without a valid signature. (#3118)

### Rust

- The unfinished Rust compiler of anyOS is gone: the commands `crust`, `ccargo`, `anyrc`, `acargo`, `rustc` and `cargo` of the Terminal. Use the real Rust from LXE instead, which anyOS Studio sets up. An update removes the old files unless you have changed them. (#2498)

### Software Update

- An update over the network now also replaces the boot loader, at the next start and in one step. Until now only a new installation or an update from the installation medium did, so corrections to the start of the computer did not arrive. (#3085)

### Settings

- The setup names a single device without a name as one, "Graphics card" and not "Display adapters". The sign-in screen writes dates in French and Italian with a small month and "1er" or "1º". (#3068)
- The pictures of the light and dark design and the accent colours can be chosen with the keyboard, also in the first setup. The uptime on the overview reads like "2 h 5 min". (#3068)
- The arrows on the Software Update page have smooth edges while they turn. (#3071)
- At 200 percent on a small screen, the pages have one scroll bar instead of two next to each other. (#3068)

### Surf

- CSS resolution queries, responsive pictures and JavaScript `matchMedia()` follow desktop scaling while the page is open. (#3193)
- Embedded live pages now follow desktop scaling when choosing high-resolution images, including after a scale change. (#2763)
- Text and high-resolution pictures on web pages stay sharp when you enlarge the desktop to 150% or 200%. (#3119)
- On pages without a doctype, Surf drops the default top margin of the first body block. Margins set by the page still apply. (#2696)
- Surf checks each email address against a form’s pattern. An empty pattern allows only an empty value. Invalid patterns are ignored. (#3126, #3163)
- Arabic and Hebrew text within a single run reads from right to left. Copying preserves the original character order. (#2409)
- Surf joins Arabic letters within words and orders adjacent styled text and links on right-to-left lines while keeping digits in reading order. (#2409)
- Surf waits up to a minute for response headers on pages, forms and script requests. A slow reply no longer causes a second GET after five seconds. Stop or Escape cancels a pending page load. (#3106)
- Submitting an incomplete form now focuses the first unhandled invalid field and keeps the page open for corrections. (#3126)
- Chinese and Japanese text can use a shared fallback font when the selected font lacks Han or kana glyphs. (#2822)
- Shift+Tab into a date field begins at its last part, on websites and in programs. (#2170)
- Links without a colour of their own can be read on dark pages. (#2170)
- Background images that arrive late now also show on parts of a page that were drawn before. (#2170)

### Android

- Android setup uses a faster XZ decoder when unpacking the system files. (#3159)
- Text that an Android app brings itself also shows a picture that it only uses as a background (#2901).
- Android apps that ask whether the clock sets itself get an answer. Stratum showed an error after adding an account. (#2218)
- Android apps with ARM64 code that write new code while they run, and have many threads, spend less time on it: 1.4 instead of 2.4 seconds in a test with 30 threads (#3052).

### Graphics

- GL Demo shows the right shadows with a 3D card, no bright spot in the shadow of the sphere and no fine rings. (#3097)

### Wi-Fi

- MediaTek's Windows drivers for MT7921 and MT7922 no longer stop at the start when a setting is missing. Checked with a modelled card only. (#1898)
- Realtek Wi-Fi cards find the memory they need more reliably on computers with more than 4 GB, such as after waking up. (#1898)
- If no driver runs your Wi-Fi card but anyOS has one of its own for it, the network menu says so. A click shows the card in Device Manager, where you can try that driver once. (#2555)

### Linux, Mac and Android programs

- Mac programs with OpenGL can draw through the graphics card's Vulkan driver, like those with Metal. A moving test picture was right on an RTX 5090. Without a card the processor draws as before. (#3105)
- LibreOffice Writer stays visible after leaving safe mode. A late resize request could shrink the maximized document window to a single column of pixels. (#3018)
- Blender 3.6 for Mac can save and reopen a scene in background mode. Its window gets past Metal pipeline creation but still stops when drawing the viewport. (#3191, #3190, #3195)
- Linux worker threads can keep running when the main thread exits with `SYS_exit` (#3185).
- Inkscape for Mac no longer crashes when you browse for a file to open from its welcome screen. (#3047)
- Mac programs can query the character set of an explicit locale with nl_langinfo_l. Blender now gets past this startup check. (#3186)
- Linux programs that wait for a pipe, a local socket, a FIFO or a file lock go on waiting after a signal if they asked for that (`SA_RESTART`). Before, the call ended with an error. (#2434)
- In Zotero for Mac, choosing Book or Journal Article from the New Item toolbar menu now creates the entry. (#2985)
- Linux programs can collect a child’s exit status with waitid using a process descriptor (#3171).
- Linux programs such as `ionice` can query the default I/O priority of a thread (#3170).
- The name of a UNIX socket stays in its folder until a Linux program removes it, as on Linux. Before, it was gone as soon as the socket was closed, and programs that then removed it reported an error. (#2413)
- Linux programs with several threads no longer crash when one thread unmaps a file while another one ends or saves it with `msync`, and the file keeps every change. (#3153)
- Linux programs now see an empty list when they ask for IPv4 options on a connection without any. Previously LXE returned four zero bytes on x86-64 and an error on i386. (#2433)
- Linux programs such as Python can move data between two pipes with splice or copy it with tee (#3130).
- Linux programs can query the scheduling interval with sched_rr_get_interval on x86-64 and i386 (#3128).
- LXE reads package names and architectures while finding the records in the Debian package list, reducing the time to prepare a package lookup (#3127).
- Copy and paste up to 1 MiB of text between Linux programs and the desktop. Previously, copying more than 64 KiB left the old text on the clipboard. (#2254)
- Linux programs can open a direct subdirectory beneath a directory they already have open, including after a rename. GNU tar uses this when extracting nested files. (#2435)
- Mac programs can show a palette of 72 colours and the desktop colour picker together, with room for OK and Cancel (#3049).
- VLC for macOS shows H.264 films correctly from the start. Before, the picture was grey and distorted for the first seconds (#3115).
- The menus of VLC for macOS no longer end in an error while a film plays (#3116).
- Visual Studio Code for macOS no longer loses its graphics process three times at every start. Metal functions can now read a picture with several samples for each pixel while they draw into it (#3052).
- Visual Studio Code and other Mac programs of several processes no longer fill the memory with pieces that they had given back (#3052).
- Mac programs that draw with Metal no longer crash when the memory is almost full. They are told that there is none (#3052).
- Mac programs for Apple Silicon with many threads need less memory. Visual Studio Code took 3.2 instead of 4.1 GB in a test on Linux. (#3052)
- Mac programs for Apple Silicon that write new code while they run, and have many threads, spend less time on it: 0.35 instead of 0.72 seconds in a test with 30 threads (#3052).
- Mac keyboard events now use the same keyboard layout as Carbon when programs ask what a key produces with different modifiers (#3021).
- Icons in DBeaver have the right size, their small buttons are no longer blue squares, and texts that were black on dark grey are readable. (#3100)
- Linux programs that were installed without D-Bus have sound as well. Before, they started without it and nothing said why (#2493).
- `apt-get` in the Linux shell installs tmux, zsh, screen and other programs that register a shell. The installation ended with an error, because a list of the shells was missing (#3096).

### App Store

- When you return to the Store after removing a Windows shortcut elsewhere, the Store updates the installed list and closes the removed shortcut’s details (#3078).
- Ctrl+F keeps focus on the current page while search is disabled before acceptance of the Store terms (#3098).
- Code::Blocks IDE now lists the Debian and Microsoft Store editions together when both are available (#3051).
- The Store recognizes Windows installers delivered by Microsoft under a matching checksum instead of a file name ending in `.exe` or `.msi` (#3050).

### Windows programs

- When a required private DLL is missing at startup, WXE ends the process before running the program and names the missing DLL in the serial log. When you start the program with `wxe run`, the message also appears on standard error. (#3002)
- Windows programs that list a folder see when a file was created and last used, instead of the year 1601 or no date. (#2628, #2629)
- A Windows program that asks for its own path with too little room is told so, and does not go on with a shortened path. (#2605)
- Files that a 64-bit Windows program opens no longer stay open in the programs it starts, unless it asks for that. Opening a folder like a file fails as on Windows. (#2467)
- Windows programs that wait for changes in a folder with an event, with a routine or in a thread of their own are told about them. Before, only those with a completion port were. (#3150)
- Windows programs can open a file again through a handle they already have. The setup of paint.net needs this to unpack its files. (#2972)
- Windows programs accept signatures of software makers that were made with Microsoft’s signing service, such as that of paint.net. (#2972)
- When a Windows program asks for a message to stay on top, clicking its main window now leaves the message visible and its buttons accessible. (#3206)
- A Windows service that is removed while it still runs is gone once it has stopped. Before, removing it failed and its entry stayed, so installing it again failed too. (#2429)
- A Windows service can be started again right after it has stopped. Before, this sometimes failed because it still counted as running. (#2429)
- Classic Windows dialogs use the same font measurements for layout and coordinate conversion. Lists, column headings and toolbar labels follow the window scale. (#3146)
- Removing a Windows program now clears its launcher promptly even when anyOS kept a copy of its desktop shortcut. (#3164)
- Windows cleanup scripts can wait for an uninstaller to close and then delete their own batch file. (#3152)
- Windows buttons that allow multiple lines now wrap long labels, including both “Find All” buttons in Notepad++. (#3145)
- WXE includes basic file, process, registry and service commands for both 32-bit and 64-bit programs. (#3160)
- Windows applications can exchange local mailslot messages within the same account and query their named object directory. (#3161)
- Windows programs can measure the height of their menu bar when sizing a window. On a 1024 × 768 desktop, gVim now opens with 25 rows instead of two. (#3131)
- Copy up to 1 MiB of text between Windows and anyOS programs in either direction (#2864).
- VLC for 64-bit Windows no longer cuts off the bottom of letters in menus and settings (#3083).
- The setup of Everything no longer stands still for a minute, and services that report a combined type are seen as running. (#3141)
- Visual Studio Code and other programs built on Node no longer stop with a TTY error when they are started from the desktop. (#3156)
- Large 64-bit programs with many processes need much less memory, because the processes share the pages that they do not change. Visual Studio Code and the browser used 2.4 GB instead of 4.7 GB in a test. (#3157)
- Windows programs get pipes of the size that they ask for. Before, a program that wrote more than 4 KB before reading stood still. Large writes to a pipe arrive complete. (#3183)
- A Windows program that needs .NET Framework says so when it is missing, and offers the download page. Before, it ended without a word. (#3188)
- Programs made with Windows Forms measure their texts correctly and can copy to the clipboard. Before, programs like KeePass ended with an error at the start. (#3192)
- Windows programs with a field for formatted text can save files of every type but .rtf. Before, the dialog only took .txt files. (#3202)
- The menu and the shortcuts of KeePass and other Windows programs work that create their menu before the window. It also stands above the tool bar again. (#3202)
- Windows programs can create a text field that starts with a long text, and measure parts of a text with GDI+. KeePass needs both for a new database. (#3202)
- 64-bit Windows Forms programs no longer end when they show a tooltip, and their menus open right below the menu bar. (#3202)
- Windows programs that watch over their file dialog learn the chosen file. Before, every Windows Forms program saved under the suggested name in its own folder, and KeePass failed to save. (#3202)
- Menus and tool bars of Windows programs no longer turn black where nothing changed, and 64-bit Windows Forms programs show their labels, check boxes and buttons with pictures. (#3202)
- Windows Forms programs show their tabs, and the pages begin below them. (#3202)
- Installer pages show all choices inside a group box. (#3142)
- Settings shows the product version of new Windows shortcuts when the program supplies one. Run `wxe apps` to update existing shortcuts. The command also works before the first Windows program starts in a new account. (#3078, #3104)
- Setups made with Inno Setup, such as those of Git and WinMerge, finish after an administrator has approved them. Before, they stopped with "CallSpawnServer: Unexpected response". (#3155)

- The 64-bit setups of Notepad++, VLC and others suggest and use `C:\Program Files` instead of `C:\Program Files (x86)`. (#3082)
- A Windows program that asks a window of another program gets its early answer at once instead of waiting until the window has finished its work. (#2815)
- SumatraPDF shows its page and search fields in the light colours of its toolbar, and its menu button opens the menu. A click into the search field places the cursor there, and Enter in both fields searches or opens the page (#3022).
- Enter in a text field reaches Windows programs that wait for the typed character instead of the key (#3022).
- Windows programs can put any window into an empty label, move windows of different parents in one step and show a submenu in several menus (#3022).
- Windows programs can open web addresses of up to 2083 characters in the browser, 235 before (#2531).
- More 32-bit programs built with MinGW start, such as MPlayer. (#3101)
- Programs that import `DwmEnableComposition` by its number start, such as Outcast 1.1 after its start window. (#3059)
- 32-bit programs can ask for a crash report without being ended. (#3055)
- A 64-bit Windows program that brings its own `dbghelp.dll` gets that one, and it writes crash reports with names and the list of calls. x64dbg starts with its own. (#3113)

### Devices

- If a Windows driver for the I2C controller of a notebook does not start or stops working, the built-in driver takes over and the touchpad keeps working. Before, it was gone. Tested with emulated devices only. (#2034, #22)
- A USB camera or microphone that answers slowly no longer holds up other devices at the same USB 3 controller while a program opens it. (#2034, #1942)
- A USB camera or microphone is switched off at once when its program is ended, also in the middle of opening or reading. Before, the camera could stay on and was busy until you plugged it in again. (#2034)
- Notebook touchpads on I2C no longer wake the processor 250 times a second while nobody touches them. (#1863, #3074)
- Special keys of LG, Panasonic, Toshiba, Dynabook, Fujitsu and Xiaomi notebooks work, such as display, brightness and muting the microphone, as do separate buttons for the radio. Checked with models of the firmware, not yet on a real notebook (#3074).
- Touchpads of ELAN that use the protocol of their maker on I2C instead of HID move the pointer, scroll and tap. Firmware names them ELAN0600 and similar. The driver starts by itself for such a touchpad. It has only been checked with an emulated touchpad, not on a real notebook (#3074).
- The anyOS driver for Intel Wi-Fi cards built into the chipset takes over a card that the firmware of the computer has already used, instead of refusing it. It must still be chosen in the Device Manager. Not yet confirmed on a notebook. (#2555)
- After a Windows program is removed in Settings, its icon on the desktop goes too, even when the uninstaller deletes the shortcut last. The entries of its other modes leave the open list of apps at once. An icon left behind by an older version disappears when it is opened (#3086).
- Drivers of Windows give their device the right address for every block of memory. Before, a device could get an address without memory behind it. Tested with network and disk drivers in a virtual machine. (#3105)

### Wired network

- New driver for Aquantia and Marvell AQtion adapters with up to 10 Gbit/s: AQC100, AQC107, AQC108, AQC109, AQC111, AQC112, AQC113, AQC114, AQC115 and AQC116. Checked with a model of the chip, not yet on a real one. (#2713)
- For trials: with the start parameter `realtek_fw`, adapters with Realtek RTL8168G to RTL8168H, RTL8125, RTL8126 and RTL8127 get the corrections of the maker for their port. Checked with a model of the chips, not yet on a real one. (#2713)

### Forger

- The settings have a page "Display": window or full screen, and how many points the land is drawn with. Menus and text stay sharp, and "Auto" draws fewer points when the graphics card does not keep up. On Windows, Linux and macOS there is also a borderless window, the choice of monitor and resolution and a limit of pictures per second. A new resolution goes back by itself unless somebody confirms it within 15 seconds. (#2303)
- Pike dart from cover in deep lakes and leave ripples when chasing small fish near the surface. You can still catch them with a rod. (#2303)
- Snakes bask in the desert by day and scorpions roam at night. Both warn before striking. A laboratory bandage lets you start healing again. Multiplayer hosts and guests must update together to protocol 47. Existing worlds still load. (#2303)
- Rain makes grass, earth, sand, wood, brick and cloth darker instead of paler. Metal, clay and ice keep their colour. With a card for 3D, drops stand on window panes. (#2303)
- With a strong card for 3D, puddles fill the real hollows of the ground, mirror the slopes around them, show the rings of the drops and dry up slowly. Snow has grains and blue shade there. (#2303)
- The edges of snow are round. (#2303)
- With a strong card for 3D, sunbeams fall through leaves and dust, clouds cast shadows that wander over the land, shadows are dark right below feet, stones and blades of grass and get softer further away, and the air trembles over hot sand. Leaves tumble out of the trees and glow when the sun stands behind them, the wind carries sand over the dunes, embers rise from fires, and dust lights up in the sun. Settings have a page "Effects" where each can be switched off, and a card that falls below 50 pictures per second gets less of it by itself. Nothing changes on weaker devices and in the browser. (#2303)
- With a strong card for 3D, trunks have real bark: deep furrows on oaks, scales on spruces, moss on the shady side and pale lichen. (#2303)
- With a strong card for 3D, oaks and spruces have grown anew: trunks that fork into boughs, small leaves with the sky between them, hanging twigs of needles, and no two trees alike. (#2303)
- With a strong card for 3D, fallen leaves and ferns cover the ground of woods, high grass stands in clumps on meadows, and colours are deeper, without a pale veil. The page "Effects" of the settings turns each off. (#2303)
- People and animals follow the slope they stand on, with every foot on the ground. Before, they stood level on a hillside. (#2303)
- Heads, wings and tails of animals no longer stick in walls. (#2303)
- The dial of the radiation counter shows only while the counter is in the hand or measures something. (#2303)
- Stone, ore, metal, wood and glass crack where the tool meets them. The cracks grow over the block and follow its shape. (#2303)
- Without a card for 3D, torches, lamps, candles, camp fires and lava light up what is around them. Caves there are no longer almost black. (#2303)
- What breaks falls into pieces of its own kind: chunks of stone, splinters of wood, lumps of earth, torn leaves and shards of glass, with dust in its colour. (#2303)
- With a card for 3D, grass bends where somebody walks and stands up again. (#2303)
- Water gives way: whoever wades pushes a wave ahead, animals leave a wake, and what falls in makes rings that come back from walls. (#2303)
- With a strong card for 3D, materials have depth: joints and stones lie deep or stand out, throw small shadows, and each shines in its own way. (#2303)
- Torches have a round stick, a head of cloth and a living flame. (#2303)
- Ice, gravel, sand, clay and fallen stones in caves are as rounded as the rock around them. (#2303)
- Below the surface of a lake in a cave it is dark, and no sun plays on the rock any more. (#2303)
- Lakes in caves have a curved shore instead of square corners. (#2303)
- Caves have rounded, uneven walls and ceilings of rock instead of cubes. What players dig or build keeps its edges. (#2303)
- On land that somebody levelled, thawing snow no longer stays in straight strips, and near sea level grass has fewer dark patches. (#2303)
- Tall trees no longer have a dark band around their trunk. (#2303)
- At high water, ice ends in a soft edge instead of a zigzag along the old shore. (#2303)
- Forger: whoever digs into a hillside no longer sees through the rock when standing close to it. The head now keeps its distance from sloping ground too. (#3079)
- Shallow water ends softly and in curves instead of along a hard, angular line. (#3080)
- Without a 3D card, gravel, sand, grass and snow meet in smooth lines instead of a zigzag along the blocks. (#3080)
- The middle of a sunflower stays with its petals in the wind, and its head is closed from behind. (#3081)
- While you dig, you see your own hands: a pickaxe strikes stone, an axe chops wood, and without a pickaxe you dig with bare hands. The last blow breaks the block, and chips of it fly. (#3084)
- With a 3D card, the shadows of trees move with their boughs in the wind. (#2303)
- With a 3D card, distant woods and houses darken the land around them, and snow lasts longer in their shade. (#2303)
- With a 3D card, the skin of your own hands has warm, natural tones instead of looking pale in the sun. (#2303)
- Pits and low land without water nearby no longer look wet and dark. Only shores still do. (#2303)
- Snow does not stay on trees for good: in the thaw it slides off the boughs in lumps and drips, a strong wind blows it away as powder, and the first blow at a trunk shakes all of it down. (#2303)
- With a 3D card, snow also lies on the inner twigs of trees. Before, smooth green diamonds showed there. (#2303)

## 0.7.10701 (2026-12-31)

Focus: Stabilize.

### Linux, Mac and Android programs

- A program with several threads no longer ends when one of them writes to memory that another one gives back at that moment, shortly after a fork (#3058).
- The Store can open Linux programs with colons in their names, such as Code::Blocks IDE (#3056).
- Linux programs such as Geany that ended at once after an interrupted installation start again. LXE makes up for the missing steps at the next start, without a question (#2951).
- `lxe init` no longer ends with an error of `passwd` when you set up Linux with your own administrator account (#3001).
- Linux programs that look at an open file through `/proc/self/fd` or `/dev/stdin` see the file instead of a link (#2852).
- Linux programs that isolate themselves with Bubblewrap now also start inside tmux and as root (#3000).
- Bubblewrap can show the whole Linux system read-only and leave single folders writable, as tools do that isolate commands (#3053).
- Drag files from Finder into Linux programs that accept file drops. Only files in shared folders are offered (#2865).
- The Store recognizes the updated LibreOffice 26.8.4 download for Apple Silicon and verifies its new size and checksum (#3020).
- On a computer with little memory, a program that starts many short copies of itself no longer ends with an error. It waits until the memory of the ended copies is free again (#2447).
- LXE reuses file names and a path buffer when Linux programs read directories, reducing temporary allocations (#2802).
- DBeaver for macOS no longer ends at random while it starts. Its toolkit SWT adds a value to the menu of the program, which had no room for it, so other memory was overwritten. Every Mac program with SWT could be affected (#3043).
- Shortcuts such as Ctrl+S, Ctrl+A and Ctrl+C reach Mac programs that use SWT, for example DBeaver. Until now such a program did not get them unless the menu with them was open (#2987).
- Mac programs can use the existing single-byte output routine for one-byte writes. In host tests, jq 1.8.1 used less CPU time for JSON output on both Intel and ARM64 (#2224).
- Android apps show text that they bring themselves in a web view, such as the notes of an episode, and its links work. Pictures from the network are still missing in it. The program that draws it cannot open files or connections. Pages from the network and pages with scripts still show the notice (#2901).
- The Android WebView reports vertical scroll positions and handles scrollTo, scrollBy and clearing a scrolled page (#2483).

### Surf

- Tab moves from field to field in forms on pages without scripts. The first press stayed in the same field, so the next text landed there (#2170).
- Date and time fields can be typed in one go, such as 31122026, in web pages and in apps such as Calendar. Tab goes through day, month and year and then to the next field, and Shift+Tab goes back (#2170).
- Date and time fields of a page use its colors instead of those of the system (#2170).
- A date field that nobody filled in is sent empty and shows dashes instead of zeros, and scripts can read and set dates. A radio button without a value is sent as `on` (#2170).
- DevTools appear in the language and the light or dark design of the system. They were always in German and mostly dark (#2170).
- The selected line of a list keeps readable text when the line has a colour of its own (#2170).
- Adding a bookmark no longer stops Surf until the server of the page has sent its icon (#2170).
- The window with the bookmarks appears in the language of the system. Escape closes it and its dialogs, and Return confirms a new name (#2170).
- Address suggestions disappear completely when the last match drops out as you type (#3017).
- The address bar starts a new progress indicator when another page starts loading while the previous indicator fades (#2792).
- Scripts can write into an empty frame of a page. A script on samsung.com stopped with an error there.
- Required dropdowns now show the correct validity after a script or a click changes the selection. When a page removes the selected option, Surf selects the first available option instead of restoring an earlier scripted choice (#2980).

### Desktop

- Windows, Linux, macOS and Android programs are called by these names. LXE Manager and LXE Shell are now Linux Manager and Linux Shell (#3070).
- In a virtual machine with two displays, the second one no longer stays black when you switch from mirroring to extending, and it follows a new resolution (#2183).
- Two displays reporting the same monitor ID can keep separate scale and layout settings (#3069).
- In the installer and in the setup of a new computer, Enter keeps working after a click beside the window (#2813).
- Programs that draw 3D without a graphics card show highlights and reflections at the right strength. Powers of numbers just below one came out as almost zero (#2677).
- The app menu tells programs with the same name apart, for example Firefox (Linux) and Firefox (Android) (#3028).
- Applications started in the Terminal find files of the current folder by their name (#2431).
- `nvi` fits its window and follows when you resize it. Its status line no longer wraps into the next line (#2856).
- The shells can remove a part of a variable, as in `${name%.txt}` and `${path##*/}` (#2290).
- Loops and conditions typed on one line work directly in the Terminal, for example `for f in *.txt; do cp $f old-$f; done` (#2290).
- The dialogs for opening and saving mark an error with a symbol and readable text instead of red letters (#2813).
- Settings lists your programs and their categories in your language, and the button that resets the permissions of a program is visible again. German messages now address you the same way everywhere (#2813).
- **Settings > Display** starts with pictures of the light and dark design, followed by the resolution and scaling. Several displays appear as a picture in which you drag them into place, and a display you plug in shows up by itself. With one display, the page can look for others. Rarely used options are under **Advanced** (#3068).
- When an update waits for a restart, only **Restart now** stands out in Settings, no longer **Install all** as well (#3071).
- Settings shows the exact resolution at a scaling of 150 %, such as 1280 × 800 instead of 1279 × 799 (#3068).
- Pictures and text no longer smear while you scroll in a window that is too large for the screen, for example at a scaling of 200 % (#2813).
- Programs with a large window, such as anyTrace, also open at a scaling of 200 % on a small screen (#2813).
- anyMail shows short dates in your language, says when a folder has no messages, and only offers to mark messages as read or unread when that changes something (#2813).
- The app overview opens over a translucent, blurred background (#3072).
- In Software Update, the arrows turn while anyOS checks for or installs updates. When a restart is needed, Restart now replaces Check for Updates, even if other updates are still available (#3071).
- Sentences in the permission dialog and in the mail setup are no longer cut off, and the installer uses one name for the rescue account (#2813).
- Search fields, combo boxes and fields with suggestions take umlauts, accents and other letters outside of plain ASCII, typed and pasted. They were dropped before (#3075).
- The installer and Settings offer Spanish and Polish when their translations are installed. Spanish keyboards are available alongside the existing layouts (#3064). Their accent keys join with the next letter, as in á, ü or è. A space gives the accent itself (#2438).
- Uninstall in Settings opens the uninstaller of a Windows program, instead of removing only its entry from your apps. If anyOS finds no uninstaller that certainly belongs to the program, it says so and offers to remove the entry (#3065).
- A Windows program that you removed and installed again shows up among your apps again, also for accounts without administrator rights (#3065).
- On first start, a pencil writes the welcome greeting once in the language chosen during installation. With reduced motion, the complete greeting appears immediately (#3061).
- You can use anyOS in Polish. File, folder and message counts use Polish plural forms (#3063).
- In the App Store, Get keeps keyboard focus and responds to clicks even when screenshots finish loading while the mouse button is down (#3027).
- Windows opened by a hidden app stay hidden. Showing the app leaves previously minimized windows minimized. We rolled back a focus change after some Steam launch dialogs stayed black (#3067).
- Known limitation when showing a hidden app again — a blocking dialog may stay hidden, and an embedded window may keep keyboard focus in another app (#2941).
- Shell scripts can restart the computer and switch it off with `reboot` and `shutdown`.

### Files and folders

- In the light design, the knob of a slider and the address field of Finder stand out from their background (#2813).
- The Videos folder and the line about selected files in Finder are translated completely (#2813).
- Finder creates folders: with the File menu, with Ctrl+Shift+N or with a right click on the free area. A click there also removes the selection (#2813).
- A context menu that depends on the clicked place opens with its symbols and in the right size (#2813).
- The name of a selected folder stays readable in the icon view of Finder (#2813).
- Finder opens with your own folder instead of the whole disk. Your folder is the first entry of the sidebar, and the disk stays under Drives and on the desktop (#2813).
- The dialogs for opening and saving, and `cp`, `mv`, `rm` and `mkdir`, work with paths of up to 1023 bytes. The dialogs cut a path after 256 bytes (#2441).
- On local exFAT drives, replacing a file no longer forces an extra drive flush when both names fit in the same sector (#2888).
- Finder asks for approval when copying to the shared Applications or Library folder, regardless of capitalization. It reports when the copy was cancelled (#2813).
- Finder and the desktop keep file permissions when copying between locations on exFAT, subject to stricter destination permissions (#3024).
- In Finder, Ctrl+A now selects all files in icon view. Dragging a selected row in list view carries the whole selection. Clicking without dragging selects just that row (#2870, #2871).

### Services and web server

- `netstat -tlp` and the service settings now use the full thread number to identify a TCP listener (#3036).
- `netstat -ulp` now shows the correct UDP owner even when the thread number exceeds 65535 (#2851).
- The service manager and the web manager ask for the password of an administrator. Changes no longer need the rescue account (#2813).
- The web server gives up administrator rights before it answers visitors. It publishes only folders that everybody may read (#2813).
- A new website is no longer hidden behind the default one, so its rewrite rules work. The SSL switch is gone, the web server has no encryption yet (#2813).

### Power

- Restarting or switching off no longer hangs on the last picture while programs still write a lot to a SATA disk. If no disk answers for two minutes, the computer goes off or restarts without the last writes.
- Programs that draw 3D with the processor wake it less often. In a VM with 8 processors each drawing thread of GL Demo woke up at most 122 instead of up to 723 times per second, at the same frame rate (#2709).
- Closing 3D output drawn by the processor waits for its drawing threads before their memory is released (#3033).

### Drivers

- Realtek RTL8723DE, RTL8851BE, RTL8852AE and RTL8852BTE Wi-Fi cards have a built-in driver that you can try for one start in Device Manager. It has only been tested on models, never with a card (#1898).
- The built-in Intel Wi-Fi driver can be tried on the AC 9560, 9461, 9462 and AX101 of notebooks from Ice Lake on. None of them was tested yet (#2555).
- The built-in Intel Wi-Fi driver can be tried on the AX201 and AX203 of notebooks with Alder Lake and Raptor Lake. No such adapter was tested yet (#2555).
- The built-in Intel Wi-Fi driver can be tried on Killer AX1650s and AX1650i adapters. They are built like the AX201. No such adapter was tested yet (#2555).
- Realtek RTL8821CE, RTL8822BE and RTL8822CE Wi-Fi cards have a built-in driver that you can try for one start in Device Manager. It has only been tested on models, never with a card (#1898).
- The built-in driver for Realtek Wi-Fi cards takes memory that the card can reach on computers with more than 4 GB (#1898).
- With two graphics cards that both have 3D, programs draw on the faster one and the desktop stays on the card with the screen. Under **Settings > Display > Advanced** you can choose a card yourself. If a driver of the second card crashes, only that card is out of use until the next start. The graphics chips of Intel, AMD and NVIDIA have no 3D for programs of anyOS yet, so today this concerns virtual machines (#1959).
- `wifi connect` uses the security mode found by the scan. Networks with conflicting modes need an explicit choice in the Wi-Fi menu. The installer also offers WPA3 when the adapter supports it. (#1909)
- The network and USB drivers release their locks before checking the cable and controller state, reducing pauses when a virtual machine gets a slow reply (#2936).
- Wi-Fi joins networks of routers that are set to "WPA+WPA2". anyOS asked for the password again although it was right (#2555).
- Wi-Fi joins networks that offer WPA2 and WPA3 together. The built-in drivers for Intel and Realtek adapters use WPA3 there, Windows drivers WPA2 (#2555).
- The built-in drivers for Intel and Realtek adapters can join networks that allow only WPA3 or demand protected management frames. This was checked against a real access point program, not yet with a radio (#2555).
- With Windows drivers for Wi-Fi, networks that allow only WPA3 can be joined if the driver offers WPA3 itself. No adapter has tested this yet (#2555).
- The built-in Wi-Fi drivers take over new group keys, which many routers send once an hour, instead of losing the connection (#2555).
- Wi-Fi passwords may contain umlauts and other characters outside ASCII (#2555).
- When your Wi-Fi adapter cannot join a network because of its protection, the network menu says what helps, such as WPA2 or WPA2/WPA3 in the router. It also says so when the router may have refused the computer (#1909).
- FAT reports a write error if a USB drive is unplugged while cached writes are still reaching the drive (#1034).
- USB keyboards and mice reconnect through nested hubs. A keyboard on a second controller remains usable after the first PCIe USB controller is removed and reinserted (#1927, #2800).
- PCI hotplug checks assigned addresses before starting a driver and defers setup if the device still has bus mastering enabled (#2838).
- `sysinfo` distinguishes a failed fan query from an empty fan list. The AMD driver forwards valid GPU edge temperature readings to the sensor inventory (#2709, #2823).
- Network chips that stopped sending are started again: Realtek with 2.5 to 10 Gbit/s, Intel I210 to I226 and I217 to I219, Atheros and Killer. So far this worked only for Realtek gigabit chips. The rest of the computer goes on meanwhile. Checked with models of the chips, not yet on real ones (#2713).
- Wired network with Broadcom chips from the BCM5722 to the BCM57795, as in many notebooks and office computers from 2006 to 2014. Checked with a model of the chips, not yet on a real one. Chips with remote management are still missing (#2713).
- Wired network with Marvell Yukon 2 chips from the 88E8035 to the 88E8075, as on many boards and in many notebooks from 2005 to 2011. Checked with a model of the chips, not yet on a real one (#2713).
- Realtek RTL8168G, RTL8168H and RTL8111H no longer save power on the cable, when idle or on the link to the computer, as these chips do on Linux. Checked with a model of the chips, not yet on a real one (#2713).
- Wired network with Atheros AR8131, AR8132, AR8151 and AR8152, as in many computers from 2009 to 2012. Checked with a model of the chips, not yet on a real one (#2713).
- An Intel I217, I218, I219 or 82579 network adapter no longer keeps the computer from sleeping. The list of devices that can sleep did not know the names of these adapters. One that does not wake at once is started again until it works (#2713).
- Wired network with NVIDIA nForce chipsets from the MCP51 to the MCP89, as in many computers from 2005 to 2010. Checked with a model of the chips, not yet on a real one (#2713).
- Wired network with Intel 82566 and 82567, and with the 82562 in chipsets of that time, as in many computers and notebooks from 2006 to 2009. Checked with a model of the chips, not yet on a real one (#2713).
- Wired network with Intel 82577 and 82578, as in many business notebooks and office computers from 2010. Checked with a model of the chips, not yet on a real one (#2713).
- Device Manager shows the state of the Intel Management Engine on chipsets from the fourth Core generation on. Until now it did so on two chipsets only. Checked with models, not yet on a real one (#3074).

### Keyboard, touchpads and audio

- Special keys for brightness, volume and the radio switch work on notebooks that report them through Intel's button interfaces, as many of Dell and HP do. Checked with a model of the firmware, not yet on a real notebook (#3074).
- Special keys that notebooks of Dell, HP, ASUS, Acer, MSI, Huawei and Lenovo report through WMI work, such as muting the microphone. Checked with a model of the firmware, not yet on real notebooks (#3074).
- After a short touchpad report with the same report ID, the next complete report sets a new starting position so the pointer does not jump.
- HD Audio checks whether each speaker switched when headphones were plugged in or removed. It skips late codec replies before sending another command. If a reply never arrives, new commands to that codec remain blocked until the audio link resets.
- HD Audio drops overwritten microphone samples when it detects that recording has overtaken the reader. A full turn of the recording buffer between position checks can still go undetected.
- Holding Caps Lock, Num Lock or Scroll Lock no longer toggles the setting repeatedly. Windows programs can read the Scroll Lock state (#2658, #2659).

### App Store

- Messages in the Store name Windows, Linux, macOS and Android instead of the internal names WXE, LXE, MXE and AXE (#3070).
- The Store shows its terms of use the first time you open it. You can read them again in the Store settings and under **Settings > Apps**. Updates and removal of installed programs work without accepting them (#2899).
- In narrow windows, the Store keeps the result visible after installing or removing an app. Hover over the message to see the full text (#3060).
- Closing a Linux approval request now leaves a single message in the Store. You can try again immediately (#3057).
- Choosing Code::Blocks IDE for Linux now requests the program along with its shared files (#3051).
- Microsoft Store searches skip oversized product listings without reporting a connection failure (#3045).
- The Store can download classic Windows installers up to 512 MiB. The previous limit was 256 MiB (#3038).
- The Debian catalog now shows Dust Racing 2D and KDE Connect instead of their level editor and SMS helper (#2322).
- Use the keyboard to search the Microsoft Store, switch between editions and review an installation (#2899).
- The Store opens Mousepad when its package also installs a settings tool. App icons can load again when the network returns (#2996, #2997, #2998).
- For Chrome and Minecraft, the Store asks once for Linux setup and dependencies, then separately for the selected file. File names can contain spaces. LXE checks the package name before installing the local file (#2417, #3003, #3007, #3008).

### Windows programs

- Windows programs belong to the account that installs them. An old game that saves in its own program folder may no longer be able to do so.
- 32-bit Windows DLLs can release cached C++ type names when they unload without a separately installed Visual C++ runtime. The built-in runtime also copies and releases exception messages (#3040).
- Windows installers that append a file name to a directory keep the final backslash when normalizing the directory with PathAllocCanonicalize or PathCchCanonicalizeEx (#3044).
- Windows installers can look up more than 16 kinds of controls in one XML query. The limit remains 32 steps in total (#3042).
- 32-bit .NET programs can wait for a program that they started (#3034).
- Windows programs can start another program by its name when they say in which folder it is (#3032).
- Enter confirms a Windows dialog even when a check box has the focus. Until now it changed the mark (#3011).
- Windows programs can read file lists copied in Finder when the path to drive C uses a different capitalization (#3026).
- Git for Windows Setup displays its logo in place of a black square. The 64-bit bitmap reader accepts the RGB masks returned for native 32-bit bitmap sections (#3029).
- Windows programs can bring a child window in front of its siblings without activating the application. In Git for Windows Setup the project address is now fully visible, though a divider still crosses it (#3029).
- .NET programs that paint parts of their window themselves no longer stop with an error about GdipCreateHalftonePalette, or in 32 bits about GdipGetDC (#3030).
- Steam no longer reports at each start on an ordinary account that its registry path is not writable. After an installation, choosing Repair once is enough. Users can change registry keys that an approved installation opens to them, except those that decide about other programs or the system (#2983).
- The virtual Direct3D 9 adapter for 32-bit Windows games reports driver version 9.18.13.4052 (#3005).
- Large-address-aware 32-bit Windows programs can use addresses up to the last 64 KiB below 4 GiB. Other 32-bit programs stay below 2 GiB (#3004).
- 32-bit programs can create controls under a message-only window and move them into a form (#3009).
- Windows Forms programs can load visual styles using CreateActCtxA (#3006).
- Finder now starts the 64-bit Windows Installer for MSI packages marked x64 when they need the Windows engine (#7).
- Win64 console hosts can attach child processes to separate pseudo consoles, resize them and close them even when their pipes are idle or full (#3016).
- Windows Installer checks the current session when a deferred action tests its own missing property alongside a removal action (#7).
- Visual Studio Code for Windows opens with 8 GB of memory. You can edit and save text files and search the Extensions view. The integrated terminal and installation of the German language pack failed in testing (#2955).
- DirectWrite keeps fonts with the same matching score in their original order, including collections with more than 1,024 fonts in one family (#2955).
- Microsoft's Visual C++ package of 2008 installs and can be removed. Many older games bring it along (#2965).
- The 64-bit SumatraPDF installer now shows both button labels in full (#2893).
- More 32-bit programs can reopen standard streams, handle Unicode paths, read environment variables, format numbered arguments and read console keys without echo (#2990, #2991, #2993, #2841).
- Windows Installer checks property comparisons in launch conditions and accepts validated standard action references from merged modules (#2989, #3012).
- Windows Installer waits for its worker to close the reply pipe after an installation, removal or error. Windows processes give native helpers already closing files up to 100 ms in total to finish on exit (#2992).
- With a selection on the command line, the setup of Citrix Workspace 26.3.20 installs its programs, and Workspace opens the page where you enter the address of your company. A double click on the setup still ends with an error, because Citrix requires its own Windows driver for USB devices. Signing in to a server is untested (#2815).
- An account without administrator rights can install Windows Installer packages that are made for the current user. No password is needed, and other accounts do not see the program (#3054).
- Setup programs recognise an account that manages the computer. They ask for the password once and then continue with the needed rights (#2815).
- Windows drivers in a setup are stored and listed as stopped. anyOS never starts them and tells the setup so (#2815).
- 32-bit Windows programs download files from addresses with encoded characters such as %20 (#2815).
- Older signatures of Microsoft are accepted again when their time stamp comes from the authority that Microsoft closed in 2025. Its list of withdrawn certificates is still checked (#2815).
- A Windows program that reads the output of another one gets its exit code as soon as the program has announced its end (#2815).
- 32-bit Windows programs can show web pages through WebView2 and hold windows of other programs inside their own (#2815).
- Windows Installer packages can let you choose folders, search the disk and INI files, change INI files, start services and programs, register file types and keep values that belong to other products (#2815).
- Large 32-bit setup programs, such as the offline installer of WebView2, no longer fail at random for lack of address space (#2815).
- 32-bit .NET programs show icons and pictures from files. Before, a program with an icon of its own could stop at the start (#2815).
- 32-bit Windows programs can share timers by name, watch folders for changes and calculate with decimal numbers of OLE Automation (#2815).
- 32-bit Windows programs learn that no smart card reader is there instead of ending (#2815).
- 32-bit services of Windows programs that leave their start function early stay running (#2815).
- Windows programs belong to the group INTERACTIVE, so objects that a setup shares with the person at the desktop open again (#2967).

### anyOS Studio

- The shell in anyOS Studio starts every line at the left again, also for pipelines and error messages (#2849).

### USB

- A printer at a USB 3 controller that takes a rest, for example without paper, goes on where it stopped, for up to 15 minutes. Before, it was given up after a second until it was plugged in again. The job can be cancelled meanwhile. Tested with an imitated printer (#2808).
- In QEMU, a USB network adapter at a USB 1.1 controller (OHCI) keeps packets that are up to a second late while its link is checked. QEMU overwrote them. Tested with an emulated ASIX AX88772 (#1919).

### Kernel

- A program that ends at the wrong moment no longer leaves others waiting for its message (#2753, #2754, #2755).

### Forger

- Forger runs more smoothly on slow graphics cards, most of all at the lake and in the castle. (#2303)
- Moonlight on water is a soft path that glitters close by, no longer a row of hard white stripes.
- Rock on slopes comes through the grass with clear, uneven edges instead of slanted streaks.
- The ground around a cactus follows the slope without a gap, and a cactus beside a tree is round like all others.
- The land behind the menu is complete on slow computers too.
- Gables are smooth walls right up to the roof, seen from both sides.
- The shore stays dark and wet where the waves have been.
- Volcanoes are dull black rock instead of shiny patches.
- Without a 3D card, trees close to you have their leaves again.
- Boughs and leaves give way to the wind, and a storm tears at them.
- Boughs that grow past the trunk of another tree are twigs with needles, no longer flat dark plates.
- With a 3D card, snow melts first where the sun shines and stays longer below trees and beside houses.

## 0.6.10009 (2026-12-30)

Focus: Extend ([how releases follow each other](docs/releases.md)).

### App Store

- Search and categories now group editions of the same app. You can choose a version or use the recommendation based on recorded tests. App pages show screenshots, download estimates, permissions and known limitations (#2898).
- App Store can search Microsoft Store on request and includes a small local WinGet catalog. Windows editions show the publisher and terms before downloading an installer (#2899).
- App Store shows the original icons of 7-Zip, Notepad++, SumatraPDF and PowerToys before installation (#2322).

### Files and folders

- Finder checks the open local folder when you return to its window. Newly downloaded files appear without switching folders.

- Desktop, Documents, Downloads, Music, Pictures and Videos are now the same folders in anyOS and in Linux, Windows, Android and macOS programs. A file that Firefox for Linux has downloaded opens in the Finder with a double click, whether it is for Windows, Linux, Android or macOS.
- The first start after the update moves existing files there by itself. Nothing is overwritten: if a name is taken, both files stay. If something has to stay in an old folder, a notice tells an administrator where it is ([details](docs/user-folders.md)).
- The files of the administrator are in `/Users/root` and no longer directly on the disk.
- The folder of an account is only open to that account.
- Known limit: Notepad++ and some other Windows programs show an empty page for a file whose path has more than 260 characters.

### Your own account

- **Updating from 0.6.9171?** Sign in as `root` to install this update, even if your own account is an administrator. After the restart, sign back in to your own account.
- The Linux shell shows the name of your account, also in `USER` and for your group. It said `I have no name!` for everybody but the administrator.
- After a new installation the guide opens before anybody signs in and ends with **Your account**: name, user name, password and a memory aid for it. You sign in with it from then on, and it manages the computer. Wi-Fi, look and time zone from the guide belong to it.
- **root** is now the rescue account with the password from the installer. It leaves the sign-in screen once another account manages the computer. It stays in the power menu there: **Use rescue account**. Existing installations keep their accounts.
- Updates, drivers from System Update and `sudo` ask in a window of the system. An administrator agrees with the own password instead of that of root. The window says in one sentence what is about to happen, and **Details** opens the whole command. If data is erased, it says so at once.
- The default printer, remote access, fixed network addresses and changes in **Disk Utility** also work with the own account. Each change asks once. Before anything is erased, the question names the disk with its model and size. If its number, model or size, or the place of the chosen partition, has changed since then, nothing happens.
- **Install all** in System Update asks once for everything and names each device.
- **Forgot password?** below the password field shows the memory aid of the account and leads to the rescue account. There, **Settings > Profile > Other accounts** sets a new password (#2813).
- The memory aid also appears after a wrong password.
- Every account changes its own password in **Settings** and with `passwd`. If the new one cannot be saved, the message says so instead of blaming the old password.
- Changes to the system folders and to **Applications** need the password, also for an administrator. Finder asks when you put an app into **Applications**.
- If an account without administrator rights needs an approval, the window suggests the account that manages the computer and no longer root (#2352).
- When an account or a password changes, a copy of the old list of accounts is kept until the new one is saved.

### Programs from other systems

- `aos` runs commands of anyOS from Linux, Windows and macOS programs, for example `aos sysinfo` in the Linux terminal. They run as the signed-in user and never with more rights. The desktop asks first, and Settings > Apps takes an answer back ([details](docs/aos.md)).

### Windows programs

- Messages of Windows programs that belong in the middle of the screen open there. One of Steam was almost completely outside, so nobody could read or answer it (#2984).
- Windows Installer now checks the installation folder set immediately after costing even when the first DLL runs later (#2976).
- Older 32-bit Windows programs can read and write the C runtime variables for the startup environment and file modes (#2816).
- Windows Installer accepts three deferred Continue DLL actions at one position when opposite feature conditions and an empty property leave one action enabled (#7).
- Windows Installer uses the selected features to choose between deferred DLL actions on a fresh install (#7).
- Windows Installer accepts two deferred Continue DLL actions at the same position when a removal guard rules one out during installation (#7).
- Windows Installer supports FirstSequence property assignments and keeps property changes from DLL actions marked Continue before a required call (#7).
- Windows Installer keeps table order for unconditional Continue DLLs sharing a position between CostFinalize and InstallInitialize (#7).
- Windows Installer skips late DLL actions that require a previously local feature on a fresh install (#7).
- Windows Installer verifies repeated machine-wide scope assignments after costing without changing the installation scope (#7).
- Windows Installer keeps conditional DLL calls after an empty SetODBCFolders step on a fresh install (#7).
- Windows Installer can distinguish a removal-only DLL from a conditional DLL at the same position on a fresh install (#7).
- Windows Installer checks conditions on trailing DLL calls after costing using properties set by the preceding DLL (#7).
- Windows Installer calculates disk space for ADDLOCAL=ALL before calling DLLs in packages with flat feature lists (#2970).
- Windows Installer can run ValidateProductID between early DLL calls (#7).
- Windows Installer checks error actions between early DLL calls using the properties set by the preceding DLL (#7).
- Windows Installer checks launch conditions before the first DLL and preserves the result when later actions change properties (#7).
- Windows Installer supplies merge-module folder properties to a FirstSequence DLL scheduled at the same position (#7).
- New Windows shortcuts now explain when the System permission is missing and an app cannot start.
- The Windows loader accepts 64-bit relocation blocks without an extra padding word (#2950).
- Windows programs written in Go can open secure connections. The setup of Visual Studio Code from Microsoft Store downloads and installs the editor with an ordinary account. The editor itself does not open yet (#2955).
- 64-bit Windows programs with Node.js can read the properties of files (#2955).

- 32-bit Windows programs can query the font specified by a dialog template on the dialog and its controls (#48).
- 32-bit Windows dialogs now use measured font dimensions for layout while preserving the legacy 8-point MS Sans Serif and MS Shell Dlg layouts (#48).
- Closing a window preserves the font selected in an independent 32-bit Windows screen DC (#2945).
- 64-bit Windows dialogs can load menu resources. Both Windows runtimes provide GDI+ notification hooks and read per-user shell registry values with machine defaults (#2937, #2944).
- Windows shortcuts saved directly in the Start Menu now appear in Applications alongside those in Programs (#2298).
- Windows programs measuring text in the built-in proportional font now get the same line height before and after opening their first window (#309).
- 64-bit Windows programs can redirect error messages to a file and keep writing after closing the original file handle.
- 64-bit Windows installers can display plain text from RichEdit RTF streams. Both 32-bit and 64-bit readers support single-byte code pages including Windows-1250 (#2880).
- Windows programs using synchronous WinINet requests can now decode gzip responses with one or more members and single zlib-wrapped deflate streams (#75).
- The Visual Studio Code installer now shows readable license text. Some 32-bit Windows installers previously displayed raw RTF when a document included large numeric identifiers.
- Windows installers can register separate 32-bit and 64-bit COM servers for the same class in a personal account (#2891).
- Native launchers now receive the original Windows status for unhandled processor exceptions in 64-bit Windows programs (#47).
- Installing the 7-Zip 26.07 x64 MSI over the same EXE release now keeps existing shortcuts to the same program (#2419).
- The 32-bit 7-Zip File Manager can show the SHA-256 checksum of a downloaded file (#2858).
- The Firefox 162.0.2 installer for Windows now finishes its setup wizard from Downloads (#2866). The browser still fails to load XPCOM on first launch (#2889).
- Windows Installer can replace one older product in a supported MSI upgrade and restore its files and registry values if the upgrade fails (#2832).
- When an MSI package requests a PE checksum, WXE now checks the file before installing it from an embedded cabinet. A mismatch stops the installation.
- Windows programs using the WebBrowser control can cancel a navigation error on a local page or open a replacement page without the old error taking over (#2215).
- 64-bit Visual C++ libraries can allocate, resize and free memory through the C runtime’s `_malloc_base`, `_calloc_base`, `_realloc_base` and `_free_base` functions.
- 64-bit Windows programs can use the C runtime functions `_splitpath_s` and `_strupr_s` to split file paths and convert ASCII letters to uppercase within the supplied buffer.
- Windows programs can find the IPv4 loopback interface even without a network card. 64-bit programs can also use `GetModuleBaseNameA` to look up the names of loaded modules.
- Age of Empires III plays with sound again. It needs parts of DirectShow for its MP3 music that were missing, and ended while it loaded when there was a sound card (#2830).
- 64-bit games with Direct3D 9 draw on the graphics card. Until now they got a stand-in without shaders, and Star Wars: Empire at War ended with a message that there is no usable card (#2832)
- 32-bit setup programs that also install a 64-bit library put it into the right folder. OpenAL overwrote its own 32-bit library, so iBomber Defense did not start (#2833)
- Windows installers can unpack files into a private temporary folder when run from a personal account (#2883).
- The Windows app installer now tells you when it cannot read an MSIX package signature (#2875).
- Windows programs that need administrator approval now prompt for it. Approved programs run under a restricted account (#2352, #2882).
- With an ordinary account, Windows programs can start the services that their installation allows users to start. Steam needs this from its second start on (#2971).
- Known limit: with an ordinary account, Steam says at each start that its registry path is not writable. The first time, choose **Repair** and enter the password of an administrator. If you choose **Ignore** first, Steam stays at its logo and has to be ended. The message comes back after that. Then choose **Ignore** (#2971, #2983).
- Setup programs can write more than 256 MB at once. Before, large ones such as Citrix Workspace ended without a message.
- A Windows program that starts another one hands over the command line unchanged, and a program started by the user sees its path as Windows gives it. Some setup programs depend on that.
- A setup package may contain an empty archive.
- 32-bit programs can draw round and polygon shapes through regions. Frames around a region no longer fill the whole area.
- Windows setup programs can have files deleted or replaced at the next start, for example an uninstaller that cannot delete itself.
- 64-bit Windows games can check for legacy joysticks and audio recording devices through WinMM. The calls report when no device is connected.
- 32-bit programs can open task dialogs with progress bars and popup menus. Citrix Workspace setup now displays its prerequisites window.
- GDI+ can load a PNG when its stream contains more data after the image. This lets the .NET Desktop Runtime installer open its window.
- 32-bit Windows programs can draw with OpenGL and swap window buffers. The Mesa wglgears demo now shows its moving gears.
- 32-bit and 64-bit Windows programs can select direct Mesa or Zink with `WXE_OPENGL`.
- Windows programs that use Vulkan themselves now find the usual `vulkan-1.dll` and with it the graphics drivers of anyOS (#2805).
- Windows programs receive F10 and Alt key combinations first (#2702). If the program leaves them to Windows, F10 and Alt open the program menu and Alt with a menu letter opens that menu, such as Alt+F for File in Notepad++ (#398). Alt+F10 opens the desktop menu. F10 stepping in the Visual Studio debugger remains unresolved.
- 32-bit Windows programs can register their own handlers for invalid C runtime arguments, either for the whole program or for a single thread (#2841).
- 32-bit programs built with LLVM-MinGW can reset the floating-point environment at startup (#2841).
- 32-bit Windows programs can redirect standard streams, handle signals and use more C runtime functions for file access, memory allocation and time calculations (#2815).
- Windows programs whose windows overlap get the mouse where it points. In Notepad++ and other programs with the same text field, clicking, dragging, double-clicking and the wheel work in the text, and the right button opens the menu (#1957).
- A context menu of a Windows program that is longer than the screen can be scrolled and no longer ends behind the Dock (#1957).
- Programs that draw their text through Direct2D line by line, for example SciTE, no longer stay black (#1957).
- Context menus and status bars of Windows programs grow with the display scale. Parts of a status bar that do not fit no longer cover each other (#1957).
- Windows programs see build 19045 (Windows 10 22H2) instead of 19041.
- 32-bit Windows programs that draw with WPF without a graphics card no longer leave parts of their window white that did not change after the first picture (#2815).
- The 32-bit runtime of .NET 8 starts. It was tested with the setup of Citrix Workspace, which installs its prerequisites and shows its pages, but cannot install Workspace yet (#2815).
- 32-bit programs can use network connections with completion ports, find the network adapters and use more functions of the Windows Installer (#2815).
- Windows programs can reach servers of Microsoft whose certificate comes from “Microsoft Root Certificate Authority 2011”, for example to load WebView2. anyOS adds this authority for Windows programs only. **Settings → Certificates** names it (#2815).
- Dialogs of Windows programs open when one of their texts is only named by a number (#2815).
- Setups of Windows programs can register their parts for a new account that has not run such a setup before (#2815).
- 32-bit setups of Windows programs can see that an installation is still running. The online setup of WebView2 no longer removes itself halfway and installs with a personal account (#2815).
- Windows games can take keys and mouse as raw input only. Arma 2 starts and its missions can be played with a graphics card.
- 64-bit programs can ask how much memory the graphics card has and combine Direct3D 11 with Direct3D 12. Games made with Unity 6 can use Direct3D 12.
- Unity and .NET programs can create folders again when they pass empty security attributes. Universe Sandbox stopped loading there.
- 32-bit Windows programs find more functions that games import, among them those Serious Sam 3 needs to start, and can draw text on 16-bit Direct3D 9 surfaces.
- Windows games that ask the graphics card for the monitor get one, with all its resolutions, and can use the full screen.

### Linux programs

- Linux desktop programs can open a local window when Internet access is switched off (#2903).
- Linux programs can use `openat2` for ordinary files on x86-64 and i386. Unsupported path restrictions still return `ENOSYS` (#2435).
- You can start a detached `tmux` session and read its output from another client. When a Terminal tab closes, programs that received its terminal descriptor can detect the hangup.
- Linux programs can tell an open pipe from a closed descriptor when they ask for terminal settings.
- LXE now rejects unknown `madvise` requests and reports that clearing memory in a child process with `MADV_WIPEONFORK` is unsupported.
- Linux programs can open downloaded Windows installers and Debian packages with the anyOS installer for each file type. The usual permission prompt for native commands still applies.
- The App Store can now finish setting up Linux when a personal administrator account installs its first Linux app (#2873).
- If Linux setup failed before the update and Geany or Inkscape still closes at startup, install another Linux app such as galculator from the App Store once. Then reopen the affected app (#2904).
- A double click opens a document in the Linux program made for it, for example an ODT file in LibreOffice Writer. anyOS asked for a program before.
- Dragging a file or a clip inside a Linux program no longer ends the program. This happened in OpenShot, when a film was dragged to the timeline.
- LaTeX works after its installation. LyX, TeXstudio and other programs can create PDF files with it.
- The video players Celluloid, SMPlayer and VLC show the film inside their window. Celluloid crashed before, and VLC opened a second window.
- A running Firefox reliably takes web addresses and files in a new tab. Sometimes it said that it is already running.
- Linux programs can use `pidfd_open` to watch a process or thread exit while another thread waits for its exit status.
- Linux programs can ask anyOS to read ahead in exFAT files with `readahead` and `POSIX_FADV_WILLNEED`.
- Claude Code and other programs still start after hours of work. Once 65536 programs had run since the start of the computer, Claude Code said that its folder does not exist (#2850).
- After its installation the command `claude` is found at once in the Linux shell, like other programs that put themselves into `~/.local/bin` (#2853).
- The Linux shell opens at once and installations end sooner when many packages are installed (#2920, #2932, #2961).
- Linux games and programs such as GNOME 2048 no longer show black stripes at the edge of their picture (#2975).
- Codex CLI and other programs no longer stop taking keys in the Terminal when you type quickly (#2857).
- `tmux` works in the Terminal, with several parts of a window next to each other. Programs in them follow when a part changes its size (#2840).
- **LXE Shell** opens the usual Terminal with a Linux shell, and `lxe shell` stays in the window where you type it (#2844).
- Lists of running programs show the name `claude` instead of a version number (#2846).

### Android apps

- Wikipedia, AntennaPod and Joplin now stay open when they request an Android WebView. A notice explains that the web content is unavailable (#2901).
- Android apps installed from Downloads now appear in the app launcher for the user who installed them.
- Press Ctrl+V to paste desktop text into an Android app. Switching to the app or selecting text no longer forwards the clipboard. You can paste the same text again after the app clears its copy.
- In Fossify Calendar, clicking an event near the bottom of the month now opens the correct day.
- What an Android app saves in Pictures, Download, Documents, Movies, Music or DCIM is now in the folders of the user, where every other program finds it. The app can change and delete its own files there. For all others it has to ask, as before.
- An app that looks at a picture it has just saved no longer makes anyOS ask for all pictures of the user.
- Songs opened with Fossify Music Player for Android now play once the player has read its library. It closed with an error before.
- Android editors can save a text that you picked in the file dialog. Some opened it for reading only.

### Forger

- Forger on desktop systems shows update progress and offers a retry when a download fails. (Refs #2836)
- Forger: water flows. It fills pits, runs from one into the next, and rain gathers in hollows.
- Forger: oaks and spruces have branches with real leaves and twigs instead of ragged blocks.
- Forger: the walls of a pit show the soil that is there. Ledges, bridges and the bed of the railway have lost their hard edges, and bushes no longer float beside slopes.
- Forger: narrow holes in the ground have closed, wide cave mouths stay open. Whatever players have built, planted or dug in old worlds stays as it was.
- Forger: every world has a still lake with a field of sunflowers and an old castle, also worlds from before. The game keeps a copy of an old world before the first change.
- Forger in browsers: sound no longer stutters while the picture is slow.

### anyMail

- If the database rejects a header or its metadata, anyMail keeps the previously saved folder index and flags (#2687).
- The unified inbox and conversations now sort messages from different time zones by when they were sent. Replies sent in the same second as their parent stay nested (#2828).
- Exchange sync retries a message when the local database rejects it. A rejected folder refresh keeps the previous message bodies and flags (#2824).

### Surf

- A form that posts to a named iframe without src or srcdoc now leaves the main page open, even when the response is empty.
- Surf can save gzip-encoded downloads larger than the 64 MiB page limit. It accepts up to 256 MiB compressed and 512 MiB unpacked and checks the file before saving it under the chosen name.
- A double click in Downloads opens the file once and keeps the second click from reaching the page behind the list. A single click still opens the file.
- Surf offers Mac installer packages for download when the server labels them as Apple installer XML.
- On pages that preselect a dropdown option, scripts now receive the item you choose, even when two options have the same value.
- Surf keeps waiting pages such as “Just a moment…” out of start page tiles and preserves pinned sites and custom names.
- Surf processes large initial sets of CSS variables faster.
- Surf and the other programs of anyOS reach servers that accept only P-384 or newer methods for the key exchange, for example the download page of VLC (#2881).
- When a program such as Claude Desktop opens a sign-in with Google in Surf, the bar that offers another browser now appears at once, also on pages in between. The other browser gets the address of the program unchanged, so that the sign-in can find its way back.

### Terminal

- The editor `nvi` no longer loses characters when you type fast or paste.
- Programs that use the whole window, such as `tmux` and Claude Code, no longer leave letters behind (#2849).
- A long text arrives complete when you paste it. The program could take no more keys before (#2849).
- Arrows, corners and other signs of Linux programs no longer appear as empty boxes when a similar sign exists (#2845).

### Wi-Fi

- **Known problem:** on a ThinkPad P15s with Intel AX201, signing in can fail since 0.6.9171 although the password is right. This version does not fix it yet.
- When connecting to a Wi-Fi network fails, the window asks to check the password only if the router did not accept it. Otherwise it says that there is no connection yet, and the password stays in the field for another try.
- A new attempt to connect no longer shows the reason of an earlier one.
- With a Windows Wi-Fi driver, anyOS reports a connection only once it uses the radio, and tries that again while another network adapter is busy.

### Power

- `sysinfo --power` shows what keeps the processors from resting: interrupts by device, events of the firmware by source, and the threads that end idle time most often. It only counts. One line in the log names a firmware event that does not stop.
- Fixed incorrect offline reports when multiple ACPI power adapters are present and firmware methods cannot run (#2829).
- Fixed intermittent missing ACPI temperature readings and inconsistent CPU power reports during driver fallback.

### USB

- A USB 3 controller asks a new device up to three times how it is set up, and then the way Windows asks. If a device still does not answer, the log names it. Tested with emulated devices.

### Mac programs

- Mac menus accept a per-menu appearance preference without changing the appearance of other menus (#2985).
- Mac popup cells now use their active menu for automatic item validation (#2986).
- Standalone Mac popup cells use their preferred menu edge (#2988).
- Mac text editors can query the distance from the baseline to the bottom of a text line (#2987).
- CoreAudio reports denied access when a Mac app asks for the device list without audio permission and no microphone is available (#2979).
- Mac apps can look up known application bundles by identifier, creator or file name with the older Launch Services interface (#2981).
- Mac programs can find the current user’s existing home folder through the older Folder Manager interface (#2977).
- Mac apps with a bundle identifier can install alongside a different app of the same name and keep their “(Mac)” suffix on updates (#2952).
- Mac apps can now subclass `NSDocument`, track edits and link a document to its windows (#2900).
- Mac document controllers now accept and report an autosave interval. Automatic file saving remains unsupported (#2908).
- Mac text views can request a redraw without recalculating the text layout (#2910).
- Mac editors can query which glyphs overlap a rectangle using existing text layout (#2912).
- Mac editors can replace shared text storage and layout managers while retaining the text views and their selections (#2913).
- Mac applications can set the legacy image caching preference on individual images and their copies (#2914).
- Mac apps can select a single option by row, column or tag in a matrix loaded from an interface file (#2918).
- Mac preference windows can store the click-and-drag preference and first movable item index for each toolbar. The customization palette remains unavailable (#2921).
- Mac text editors can supply a glyph generator and attach horizontal or vertical rulers to scroll views (#2905).
- Carbon maps standard theme fonts to Core Text font roles (#2902).
- MXE reports menu item margins and separator height to Carbon applications (#2911).
- MXE respects per-window hiding and restores keyboard focus when showing the app again (#2915).
- MXE keeps full-screen content limits separate from normal window sizes (#2916).
- AppKit reports the current drawing view across nested draw calls and focus locks (#2919).
- MXE lets toolkit applications select and clear the key window (#2922).
- AppKit uses the existing scalable font for legacy screen font requests (#2923).
- MXE keeps the main window separate from keyboard focus when hiding and restoring windows (#2926).
- MXE now measures individual glyph advances in Mac fonts using CoreText (#2927).
- Mac apps can reuse the regular and bold default system fonts across autorelease pools (#2933).
- Mac text views update their layout and selection when an app reports changes to its own text storage (#2943).
- Mac programs can query the top of the main thread’s stack from any thread, including on Apple silicon (#2946).
- Mac programs can read and write XDR integers, floating-point values, byte sequences and strings in memory and files (#2949).
- Mac apps can select the drawing font and point size in an explicit or current graphics context (#2947).
- Mac programs can now open a SystemConfiguration session with options. Network settings in this store remain empty (#2969).
- MXE preserves menu and menu item subclasses when copying nested menus (#2935).
- Mac apps can query menu sizes. The calculation includes separators and skips hidden items (#2942).
- Mac apps using legacy WebKit views can connect their frame load delegates during startup. Embedded pages remain unsupported (#2924).
- Mac apps using the older file manager API can list the immediate contents of a directory (#2929).
- AppKit exposes dynamic light and dark colours through the System colour list (#2907).
- MXE keeps script paths out of document events and delivers opened files to Carbon readers (#2909).
- Mac package installers now keep directly required frameworks inside each app bundle (#2896).
- Newly installed Mac apps with Display access now explain when missing System access prevents MXE from starting (#2890).
- MXE can open Mac apps whose startup script names a Mach-O interpreter inside the same app bundle.
- R for Mac works with its own window: the console takes input and shows answers, the script editor has colours and line numbers, scripts can be saved and opened again, and plots appear in a window (#2953, #2954). Its help pages stay empty.
- Mac text views with their own drawing take keys, the mouse, undo and completion, also in long texts (#2953).
- Mac programs with documents have New, Open, Save, Save As and Revert. They ask before a window with unsaved changes closes and before the program quits (#2954).
- IDLE for Mac, the editor that comes with Python, starts and works: its shell takes input, and its editor saves and runs programs. Before, Python programs with Tk whose main window is hidden never finished starting (#2942).
- Turned text in Mac programs has the right distance between its letters, for example at the axis of a plot (#2953).
- Mac apps for Apple silicon can pass up to four arguments directly in registers for common memory, string and file operations. This reduces argument copying when tools such as jq write JSON.

### Kernel

- The system log stays readable when the first program after a start crashes, and lines after it no longer hold up a processor on computers with a serial port.

## 0.6.9171 (2026-12-29)

Focus: Stabilize and Optimize, with drivers for more notebooks ([how releases follow each other](docs/releases.md)).

### USB

- Printers on USB 3 controllers can print. All data for them was refused before. A program that ends while it prints or shows a camera no longer blocks the device for the next one.
- A USB device that hangs while it is set up no longer switches off all other devices on the same USB 3 controller. A controller that stops is started again by itself, also while a stick is being read.
- Keyboards and mice on USB 3 keep working while another device that does not answer is being set up. They could stand still for about two seconds.

### Desktop and apps

- Terminal shows no tab strip while only one tab is open. The button for a new tab is in the title bar.
- anyMail keeps the filters in the message list and the search options near the search field. Keyboard shortcuts no longer act on messages that a filter hides.
- anyOS Studio includes the C compiler in the tools it installs for a new anyOS app.
- Ctrl+Tab and Ctrl+Shift+Tab now switch tabs without moving keyboard focus to another control.
- In anyMail, zoom and print the message in the active tab or window. Export keeps the original message bytes. Dropping a local file link now handles spaces and literal percent signs separately.
- Sound keeps working for all programs if one of them crashes at the moment it starts to play.
- Symbols in folder lists and other trees now grow with the display scale.
- Settings → Devices now shows the names of controllers and other devices instead of numbers. Devices that need no driver are no longer listed as missing one.
- Notifications are sharp at display scales above 100 %.

### Surf

- Links in Linux programs open in the browser of the user. Settings → File Types → Web browser offers Surf and installed browsers such as Firefox ESR. An open Firefox shows the page in a new tab.
- Surf shows how far a page has come behind its address, and a turning ring in tabs that are loading. The address stays readable.
- The Google sign-in of ChatGPT now reaches the form of Google in Surf. Nothing after that form has been tested.
- Surf no longer stops when objects of a page would inherit from themselves, which happened on the sign-in page of claude.ai. Google refuses its sign-in script to Surf, so sign in there with Firefox.
- Surf draws pictures of pages on canvases, and scripts can no longer read pictures of other sites from them.
- The Event Viewer lists failed requests and uncaught errors of pages in Surf, without addresses, server names or words of the page.
- Surf writes no page texts or addresses into the system log.
- Surf restores page history across callback redirects. Reload keeps the full destination when the address bar shows only the site. Failed page requests can be retried from the error view.
- An empty tab in Surf now shows a search field and tiles of the sites you open most, with a small picture of each page. Tiles can be pinned, moved, renamed, removed and added. The pictures stay on this computer; pages with a password field get none.
- When Google refuses a sign-in in Surf, a bar above the page offers to open it in another installed browser or to install Firefox from the App Store. The menu has **Open in another browser** for every page. The other browser only gets the address.
- Surf suggests known pages and searches while you type. For the searches it sends the typed words to the chosen search engine, but no complete addresses, mail addresses or long numbers. A switch in the settings turns this off.
- Surf no longer closes on temu.com, but the page still stays empty. Scripts on zoom.com and paypal.com that stopped with an error now run.

### Windows programs and games

- Steam shows its picture while it loads. Windows programs that keep drawing after their window grew stay visible.
- Windows games that hide the pointer, hold it in place and read raw mouse input now receive the full motion.
- Windows of 32-bit Windows programs get the keyboard when they are activated, and programs can ask for it.
- 32-bit Windows programs can find the DirectDraw adapter that belongs to a monitor. Arma 2 gets past its crash at startup but stops at DirectInput.
- Steam no longer stays black on a virtual machine whose graphics card offers Vulkan.
- Visual Studio 2026 closes without a crash. A program may still draw to a window while it closes, as on Windows, and calls on a window that is gone name the reason (#2671).
- Visual Studio 2026 stops at a breakpoint in a C# program, continues and ends the program (#2702). Stepping with F10 and the lists of variables and calls do not work yet.
- Removing one of two Windows programs with 32 and 64 bits keeps a system setting that both installed.
- Windows programs look up the functions of a DLL in about a third of the time, and get and return memory in about half.
- Windows dialogs can pass Enter from a radio button to the default button. Relative mouse input respects a smaller cursor clip immediately.

### Linux and macOS programs

- Linux programs use the fonts of anyOS unless the program or the document names another one.
- LibreOffice Impress starts its slide shows. Escape now reaches Linux programs in full screen, Alt+Enter still leaves it.
- Linux windows that ask twice to be maximized fill the screen again.
- Linux programs can use the newer system calls `recvmmsg`, `epoll_pwait2`, `fchmodat2` and `personality`.
- Linux programs can read the correct symbolic link when package entries differ only in letter case.
- macOS programs that open a terminal of their own no longer stop with "Not a tty" (#2569). Alacritty and kitty now open a window with a shell (#2224).
- macOS programs with a dialog that waits for an answer now receive keys and clicks from the start. **calibre 9.21.0 for Mac** finishes its first setup, shows the library and opens a book from it (#2224).

### Network and Wi-Fi

- Intel and virtual network adapters work again after they were pulled out and plugged back in. A slow adapter or a flood of packets no longer holds up the rest of the computer.
- The address of the computer is renewed in time. Before, the network could stop when it ran out.
- An Intel 82576 network card no longer stops receiving under load.
- A Realtek gigabit network chip that has stopped is started again. This has not been seen on a real computer yet.
- The built-in Wi-Fi driver for Intel AX201 and Realtek RTL8852BE can be used at every start, once a one-time test has connected. If a start fails, the next one uses the previous driver. It has not been fully tested on these adapters.
- Device Manager explains why a Wi-Fi test did not start, and shows Wi-Fi adapters with their own icon.

### Notebooks, energy and sensors

- Verbose startup reports SATA and PCIe link capabilities and current power settings without enabling new power modes.
- `sysinfo --sensors` and the Device Manager also show the temperature sensors that the firmware of a computer describes. This has not run on a physical computer yet.
- The Activity Monitor has a page for sensors with all temperatures and fans that the computer offers.
- Notebooks with Intel processors of the second to about the seventh Core generation now keep to a lower clock when their firmware asks for it, for example with a weak power adapter. This has not run on a physical computer yet.
- Core i processors of the first generation with two cores can also slow down on battery, if the firmware of the computer states fitting clock rates. This has not run on a physical computer yet.
- On mains power, short work after a pause gets the full speed at once. Desktop computers without a battery now count as running on mains, so lasting work gets the extra speed there too.
- A computer goes to sleep faster while programs write many files. Opening the lid or pressing a key while it is still going to sleep wakes it at once.

### Graphics drivers

- Once a one-boot test of the Intel graphics driver shows the desktop, Device Manager can use it at every start (8086:9B41, for example ThinkPad P15s Gen 1). If a start fails, the next one leaves it out. Tried in a virtual machine, not yet on a real device.
- Device Manager names the open graphics driver when the desktop runs on it, and says whether the Intel driver chosen for one start is active.
- After a graphics card has stopped copying the desktop, changes of the resolution fill the whole screen again.

### Updates

- The kernel file is 4 MB smaller, which leaves room on the boot volume for further updates.
- Files of Windows or the firmware on the start partition no longer prevent updates. They stay untouched.
- anyOS tells you after a start if an update is incomplete, and what to do.
- System updates now refuse to start when the start partition cannot be used, instead of keeping the old kernel and reporting success.

## 0.6.8798 (2026-12-29)

Focus: Extend. Android from its free sources, more games, and new drivers to try ([how releases follow each other](docs/releases.md)).

### Desktop and apps

- In anyMail, press Ctrl+Enter in the message body to send. Enter starts a new paragraph.
- New messages with apostrophes in the text now keep their preview and attachment icon in anyMail.
- Dragging mail moves it to the folder where you release the mouse. Dropping on empty space or changing the selection cancels the move.
- anyMail keeps the original message readable if saving or converting it fails. With POP3, it preserves long lines and only asks the server to delete a message after saving it in the inbox.
- Surf displays line breaks correctly in older HTML files and keeps the download name when a server sends an empty alternative name.
- The mouse wheel works before the first click in a focused window. In a virtual machine, moving and scrolling together now scrolls at the new pointer position.
- Mouse Test shows both columns at 200% on a 1024×768 screen. Shell keeps room for at least 40 columns and eight rows at the default font size.
- If WAV playback fails, `play` reports the error and stops.

### Windows and Android apps

- WinMerge 2.16.60.2 now opens the list of differences when comparing folders.
- Win64 games can resume mouse capture after Alt+Tab. Minetest 5.5.1 now starts with a level view.
- Win64 programs that use XInput can now detect when no controller is connected.
- Both 32-bit and 64-bit Windows installers can create private folders.
- In the text console, Notepad and graphical Windows apps now explain that they require a desktop.
- AXE updates remove obsolete package files and keep locally modified copies.

### Network

- Network reception resumes if a program is stopped while receiving packets.
- Downloads on RTL8139C+ adapters can continue past the first 64 transmitted frames.
- `ifconfig --health` shows network activity over three seconds without listing network addresses.

### Android

- **Android apps are back on x86-64.** Install them from the Store or open a signed APK in Finder. anyOS now includes Android 14 built from source.
- Apps can play and record AAC audio. The Store and Finder now ask for the same permissions. Camera and audio input each need your approval.
- Interrupted Android setup resumes automatically. If space runs out, anyOS keeps the old files and tells you how much space to free.
- **Web pages inside Android apps are unavailable.** Some [apps that require WebView](docs/axe/apps.md#known-limits) close at startup. Google sign-in is unavailable too.

### Games

- **Forger** opens its campaign with a flight through the valley and a narrator, always with subtitles. The orders of the campaign ask for much less, new campaigns start in green or cool country with coal near the station, and people in the village help you when you get stuck. Spoken recordings come with the versions for other systems, not with anyOS yet.
- To play Forger together, every computer needs protocol 43: this version of anyOS, or Forger 0.6 elsewhere.
- New **Forger** worlds have volcanoes, flowing lava and limestone caves. Lava cut off from its source flows downhill without multiplying. Rain fills new trenches. A roof keeps them dry, and an outlet drains them. Forger leaves older saves untouched if it cannot verify a backup before converting them.
- Tame spiders, search your bag or change seasons with commands like `/season winter`. Campaign tasks stay visible beside the map.
- **Endless Sky** for Windows reached its menu on [all 20 restarts](docs/wxe/everyday-apps.md#restart-comparison-on-anyos-068213). A separate test confirmed that it saved the landing location and payment despite warnings about missing identifiers. **OpenTTD 16.0** reopened saved maps after a cold boot. In **ClassiCube**, we started single-player from the launcher using the Inter font.
- In offline tests, players could move, fire and reload in the [Battlefield 2 demo](docs/wxe/everyday-apps.md#battlefield-2-demo-single-player-check), switch characters in Slaps And Beans 2 and use the keyboard and mouse in Back to the Future episodes 3 and 4. Dialogue choices worked in episode 5.
- **Arma 2** installs through Steam but still crashes during startup in [offline tests](docs/wxe/steam.md#arma-2-offline).

### Wi-Fi and drivers

- **Device Manager** offers a one-boot Wi-Fi trial for selected Intel cards and Realtek RTL8852BE and RTL8852CE cards. Restart again to restore your previous choice. **These new drivers have not been tested on physical cards.**
- You can also schedule or cancel a [one-boot Intel graphics test](tests/graphics/i915-trial.md) on eligible x86-64 systems (8086:9B41). Only a simulated device has been tested.
- Device Manager can show NVMe drive temperatures under **Sensors** and list more laptop fans. The firmware still controls fan speed.
- One unresponsive device no longer prevents other I²C touchpads from starting. On affected AMD laptops, anyOS waits for firmware permission to use the controller.

### Surf

- Press **Ctrl+P** to print a web page or save selected pages as a PDF. The site’s print layout leaves the screen view unchanged.
- Use **Tab** and **Shift+Tab** to move between links, buttons and text fields. At either end, focus returns to the address bar. A website can open a second tab and exchange messages with it.
- Animated drawings in embedded pages now follow the site's colors and visibility settings. Right and middle clicks no longer activate page buttons. Typing replaces text selected by a page script.

### Office and mail

- **anyMail replies from the account that received the message**, including in the combined inbox. Reply All lists each address once and keeps names like “Müller, Anna” together.
- Click **To** or press **Ctrl+Shift+C** to show Cc and Bcc. Filled fields stay visible. The **Message** menu includes Reply All, Forward, Move to Archive and Delete.
- Reopened drafts keep their account, conversation and sender alias when available. If you change the same draft in two windows, the window you save from last creates a separate copy. Further saves update that copy. Closing an unchanged window creates no copy. If saving fails, you can keep editing and try again.
- New HTML messages have text previews. anyMail checks for attachments when it downloads a message during sync, on opening or for a filter. You can save files from messages without text. Filenames keep accents and semicolons. When saving several files, anyMail numbers later ones to avoid conflicts.
- anyMail handles long IMAP searches and checks for conflicts before moving messages within one account. Filters verify local copies before removing originals. If an import fails, anyMail keeps the original folder list or `.eml` file available.
- **Setup of Microsoft Office for Windows gets past error 1603.** In an offline test with the German 64-bit version, a stopped installation [continued to the end](docs/wxe/installer.md#office-integration-and-shared-registry-values). Test programs then created, saved and reopened a file each in Word, Excel and PowerPoint. Outlook reached its license page. We have not yet confirmed a complete installation from the internet. PowerPoint can still omit text from PDFs.

### Windows, Mac and Linux programs

- Linux support is a release candidate. Windows, Mac and Android support are in beta. See [tested programs](docs/app-compatibility.md).
- **Windows** programs can exchange file lists on drive C through the anyOS clipboard. Finder can share files with other programs. More games recognize keyboard input. 64-bit programs can change the screen resolution.
- [Visual Studio Community 2026](docs/wxe/README.md#visual-studio-community-2026) installed in one test. As administrator, we built and ran a C# console project and ran it again after reopening it. Setup sometimes stopped before workload selection. We corrected a crash of 32-bit programs that is the likely cause. The IDE still reports an error on exit.
- The Store now offers **Logseq 2.0.4 for Mac**. In offline ARM64 tests, the Mac versions of **Thunderbird 162.0** and **calibre 9.21.0** reached setup. Installation, mail and book management remain untested.
- In **Linux** apps, Ctrl+left click opens the xterm menu without closing the terminal. The xclock app supports analog and digital clocks. Apps can draw dashed lines and rectangles. LibreOffice Calc reopened an ODS spreadsheet and recalculated its formula.
- In a Linux OBS Studio test, **Stop Recording** saved the screen recording with line input. Ctrl+C left an incomplete file. In VM tests, audio in the Linux version of VLC sometimes cut out.

### Startup, battery and sensors

- AMD systems can finish starting when the processor blocks access to its clock controls.
- On Intel HWP and AMD CPPC systems, the balanced profile adjusts CPU speed requests to workload, battery use and temperature. Run `sysinfo --power` to see the current settings.
- On supported Intel and AMD processors without HWP or CPPC, anyOS can use SpeedStep or AMD P-states to adjust CPU speed.
- `sysinfo --sensors` shows available CPU, chipset and NVMe temperatures and fan readings.
- Removing a battery no longer appears as a sudden rise in power use.
- More laptops show the remaining battery charge. Surf on x86-64 now waits for incoming HTTPS data without checking every 10 milliseconds.
- The print, keyring and Linux services woke up **82% less often** in a [five-minute idle VM test](tests/services/README.md). Their first response after a pause took longer. We did not measure battery life.

### Other fixes and tools

- The system no longer stops responding when a program crashes while it writes to a SATA disk, or when the thread that serves the disk changes processors just before it goes to sleep.
- Menus cover the text beneath them and use consistent icons for common commands. Long suggestions and keyboard selections stay inside their fields.
- The desktop retries loading the saved display scale before login. Scrolling over a drawing area no longer sends an extra mouse press.
- Paint opens files whose paths contain spaces or umlauts. Markdown Viewer keeps headings, tables and code blocks readable in narrow windows.
- Closing a window also cancels its print or page setup dialog. Other windows keep their own dialogs open.
- Terminal keeps space for 40 columns and eight rows at the default font size. Redirecting `dmesg` now preserves the full log. On x86-64, search for `idle cpu=` to see how often each processor woke up.
- The Rust compiler supports integer square roots and UTF-8 encoding. It also reports unknown methods when a program ignores the result.

## 0.6.7867 (2026-12-28)

Focus: Optimize. More Windows programs, drivers, and corrections for security ([how releases follow each other](docs/releases.md)).

- **The menus of translated Windows programs are complete.** In Notepad++ in German, for example, each menu had only its own title in it, and the commands stayed English. Ticks and greyed-out commands in submenus are shown too.
- **The start menu offers the test of the AMD driver again** (*AMD 3D driver test*, computers with UEFI). The driver was in the last version, but its entry was missing. It counts for one start only. The driver has not run on a real AMD card yet, and programs of anyOS do not draw in 3D with it.
- **Drivers for Intel (i915) and NVIDIA (nouveau) graphics are in the system, switched off.** The start menu offers a test of the Intel driver for one start (*Intel 3D driver test*). Nothing loads the NVIDIA driver yet: it has not run on a real card, and its firmware is not included.
- **Notebooks save more energy on battery.** With the profile `Balanced`, newer Intel and AMD processors now raise their clock more carefully while the power adapter is disconnected. This is a first step: anyOS still uses clearly more energy than Windows or Linux when the computer has nothing to do.
- vi no longer loses what is typed right after Escape, such as `:wq`.
- **GIMP 3.2.8 for Windows can be installed and used.** It paints, and saves and opens its own XCF files. Export to PNG and JPEG does not work yet.
- **The setup of Git for Windows works.** The installed `git` creates repositories and commits files. Git Bash does not start yet.
- **32-bit Windows programs can place and turn off text input** with an input method, as 64-bit programs could before.
- **Mac programs with translations appear in the language of the desktop.** Many of them were always in English, and some in a language nobody had chosen.
- **FileZilla for Windows starts.** The portable version can filter files in a local folder.
- **Logseq for the Mac no longer ends while you type.** It asked for a check of the spelling that anyOS did not know.
- **Protected parts of a Mac program reach a helper of the same program on this computer.** Services of other programs stay out of reach for them.
- **Windows programs show their own icon in the Dock** also when their window names none, and 64-bit programs also when they set it later. They had a general picture until now. Their name is there too, also if another program started them.
- **Accounts on one computer cannot change each other's temporary files.** What a program leaves in `/tmp` can only be changed, renamed or deleted by the account that it belongs to. The history of notifications, reports of crashed programs and opened attachments of anyMail can only be read by their account. `sstore` keeps its values for each account.
- **anyOS Studio: your apps can still be built after an update of anyOS.** Each version of anyOS now says itself which libraries apps need. Studio adapts existing projects at the next build, unless you changed that part of the Makefile yourself.
- **A program ends when nobody reads its output any more**, as in `yes | head`. It went on unseen and used a whole processor.
- **Errors that go to a file have no colors or progress bars in them**, also when the program is part of a pipeline.
- **Device Manager shows the real name of NVIDIA graphics cards**, from the GeForce GTX 950 to the RTX 50 series, and the size of their memory where the driver can read it. The first sign-in shows the name, too. Almost all of them were just called "NVIDIA GeForce".
- **More 32-bit Windows games and programs start**, among them those with SDL 2. Copying pictures, icons and mouse pointers was missing for them.
- **anySonar keeps one list of favorites for all of its target fields**, up to 72. Each field offers those it can use, and earlier favorites are taken over. The subnet calculator, the certificate check, the LAN speed test and the search for network drives have favorites and a history as well. Closing the window no longer empties the saved inputs.
- **The installer works completely without a mouse or touchpad.** Alt and the underlined letter open a menu, such as Alt+T for `Tools`. The arrow keys and Enter choose an entry, and Escape closes the page or window it opened. F10 still opens the menu bar in every program.
- **Page Up, Page Down, Ctrl+Home and Ctrl+End work in all text areas**, for example in the startup log of the installer.
- **Touchpads get more time and a second try to wake up**, and empty messages, as those of ELAN send them, no longer stop the start. The touchpad of a Lenovo LOQ 16IRH8 works with it.
- **More touchpads of ELAN work.** Their setting for the mode has two bytes, and anyOS rejected the whole touchpad for that. If a touchpad describes itself in a way that anyOS does not know, the startup log now contains this description. Checked with the descriptions of three ELAN models, not yet with a touchpad itself.
- **Touchpads behave more as under Linux.** The right one of two separate buttons now makes a right click, the left one no longer does. A touchpad that does not confirm its reset or refuses a setting is used all the same, and one whose interrupt does not work is asked regularly instead. The pointer no longer jumps if the touchpad does not report that a finger was lifted. Checked with the descriptions of twelve touchpads from the tests of Linux, not yet on a notebook.
- **Sound may now work on more notebooks with Intel chipsets**, such as the Lenovo LOQ 16IRH8. Some firmware leaves the sound controller asleep, switched off or without an address, and anyOS gave up on it without a message. It now sets the controller up itself, and the system log names the step that fails. Checked with models and in a virtual machine, not yet on such a notebook.
- **Device Manager names the graphics, sound and Wi-Fi devices of the Lenovo LOQ 16IRH8**, also when no driver uses them.
- **Updates tidy up.** Programs and files that earlier versions had installed and that no longer belong to anyOS are removed once, after the first start of the new version. Files that somebody changed stay and are named in the system log.
- `tar` takes its options without a dash, too: `tar xzf archive.tar.gz`.
- **Programs start when their path contains `.` or `..`**, such as `../tool` or `/System/bin/../bin/ls`. The Terminal said that it could not start them.
- `npm install` returns an error to scripts when a package could not be installed.
- **Forger has a command line.** `/` opens it, in every world: `/time`, `/weather`, `/tp` and `/give` change the game, `/who`, `/kick`, `/ban` and others look after a game with several players. It suggests what fits while you type. In a game with others only the host may use it, and players the host trusts with `/trust`. All players of a game need this version.
- Surf: placeholders like "[[tooltip]]" no longer appear on pages that build
  their parts from templates, for example YouTube's result pages.
- Surf: large uploads over a plain HTTP connection arrive completely, even if
  the other side is slow.
- **Surf: websites keep their larger data when you close Surf.** What a page
  stores in its database (IndexedDB) used to be gone with the page. Deleting
  the website data in the settings deletes it as well.
- **File dialogs of Windows programs offer the file types of the program.** You choose under `File type` in which format a file is saved, and the name gets the right ending. Windows programs that open several files at once can do so.
- **More Windows programs find the functions they need**, among them those for links, embedded objects, web addresses and stored properties. 32-bit programs can use five more system libraries.
- **A Windows service that crashes starts again** if its settings ask for that, after the pause they name. After the first installation of such a service this works from the next restart of anyOS.
- **`wxe schtasks` in the Terminal understands Windows paths with a backslash.**
- **A deleted file with a long name does not come back damaged after a power failure.** Before, half of its name could remain. Parts of deleted names can now stay in the folder instead. They do no harm, but a check of the disk on Linux (`fsck.exfat`) can report them as `unknown entry type 0xc1`.
- **Connections do not end too early.** On computers with several processors, a rare coincidence made the network take a new connection for an expired one.
- **One user cannot take the 3D graphics away from the others.** Programs of one user could use up all places, so that nobody else could draw. A program that closes its 3D graphics while something is still running no longer waits up to five seconds.
- Programs with several threads: a thread that started while another one asked for memory could get memory that was in use already.
- **A USB device that does not answer no longer disturbs others.** anyOS switches its socket off until it is plugged in again. A USB controller that no longer reacts is switched off safely, so that it cannot write into memory of other programs.
- **USB 1 and USB 2 sockets ask new devices in the same order as Windows**, as the USB 3 sockets already do. Some devices only answer when they are asked this way. Tested with emulated devices.
- **A USB socket whose device needs longer to start is tried again.** Three failed attempts to reset the socket ended the search until the device was unplugged. Now anyOS tries again every five seconds.
- **Network cables on Intel adapters (I217, I218, I219) with remote management:** anyOS now waits when the management of the computer is using the adapter, instead of giving up the setting. Tested with a model of the adapter.
- **Network cables on Realtek adapters (RTL8168, RTL8111):** newer adapters announce received data with a message of their own and no longer depend on an interrupt line that the firmware has to describe correctly. The system log tells when an adapter takes too long to start. Tested with a model of the adapter, not yet with a real one.
- **Network cables on Intel adapters I210, I211, I225 and I226**, as on many boards for desktop computers: anyOS now waits until the adapter is ready, negotiates the speed with the other side and lets it announce received data with a message of its own. The older 82576 works as well. Tested in a virtual machine with the 82576, not yet with a real adapter.
- **The system log says how much power a notebook takes from its battery:** charge, capacity when new, use and voltage at the start and each minute without mains power, after five minutes also the average. This helps to find out why a battery empties too soon.
- **Device Manager says what every device is.** Devices without a model name are called by their maker and purpose, such as "Intel USB 3 controller (xHCI)", instead of "PCI" and a number, and graphics cards with a driver of their own no longer appear as "Driver module". Parts of the chipset that need no driver are no longer listed as a problem, and the search for drivers leaves them out, also the Management Engine of Intel computers.
- **Diff compares large files that have little in common.** The memory and time it needs now have a limit. Before, two files with some thousand different lines could need more memory than the computer has.
- **Escape no longer closes a Finder window.** It only ends renaming.
- **The overview of windows and their keys (Ctrl+Escape) fits on small and strongly enlarged screens.** Its title now appears in the language of the user.
- **Selecting several rows of a table with Shift starts at the right row.** After a program had cleared or changed the selection, the range still began at a row clicked before.
- **`awk` understands programs with text in quotes, such as `awk '{ print $1, "km" }'`.** It read everything after the first quote as text. Programs can also come from a file with `-f`. `strings` and `dd` accept file names with spaces.
- Surf: round corners look right in more places: quarter circles, tabs that are
  round only at the top, and pictures inside a frame with round corners.
- Surf: websites that change their look with a script work better: style sheets
  can be switched off, and single CSS rules can be changed.
- **Setups made with older versions of Inno Setup start again**, for example those of Double Commander and PeaZip. They had stopped with an "Application Error".
- **Two reasons why Windows programs made with Lazarus crashed are gone.** Double Commander and PeaZip still do not open their main window.
- **qBittorrent and Everything work.** The [list of programs](docs/app-compatibility.md) says what was tried.
- **The start menu has “Without added drivers”.** Choose it if anyOS no longer starts because of a driver that you installed yourself. On low screens all entries fit now.
- Surf: borders are right in more places. On Wikipedia a wrong frame stood
  around one of the search results, and disabled arrows were black.
- Surf: borders without a colour of their own have the colour of the text, for
  example on buttons. Lines and borders with depth have the right shades.
- **Linux programs of the administrator run as a user of their own.** The first start after the update prepares their folder once, which can take a moment. If several people have accounts on your computer, please look through this folder once, including the hidden files, and remove what you do not recognize: `/System/var/lxe/rootfs/home/lxe-0`.
- **Mac programs keep their settings apart from other accounts.** The folders with their settings, and what is being installed, are now closed to other accounts on the same computer. Restart the computer after the update. The first start of a Mac program may say that other accounts could open these folders. That only means that they were not closed before, not that somebody did it. If your computer has several accounts, administrators who used Mac programs should look through `/Users/root/Library` once and remove what they do not know. Files of other accounts are moved to `/Users/root/From other accounts` at the next start of a Mac program.
- **The translated code of Mac programs for Apple silicon is sealed.** anyOS keeps it on the disk, so that the next start is faster, and now seals it with a key from the keyring of your account. Code that somebody changed is not used. The first start of each program after the update takes longer.
- **Archives, packages and repositories are unpacked more strictly.** `tar`, `unzip`, `git`, `npm`, `acargo` and Backup & Restore refuse entries with invalid names, say which ones, and return an error. `npm install -g` no longer replaces commands of others.
- **Apps whose name contains spaces or other special characters keep their passwords.** They move to a safer place when the app is started for the first time. If two installed apps have almost the same name, such as "My App" and "My_App", nobody can tell whose password it is. Then the app asks for it once more.
- **anyOS Studio lets only you reach the debuggers for Java, Node.js and Python.** Servers in a program that you debug are now reachable only from your own computer.
- **anyOS Studio keeps its temporary files where other accounts cannot change them.**
- **`dbgserver` and virtual machines take GDB only from your own user on this computer.** `--port` and `debug=PORT` no longer work from another computer. GDB in the Linux environment can use `--sibling-socket` or `debug=/PATH`.
- **The settings for FTP and VNC and the Web Manager ask once whether they may use the network.** The servers that you switch on there work with the rights of these programs. Servers that already start with the computer go on without a question.
- **The settings for FTP and VNC and the Web Manager show whether their server can really be reached.** Until now they said "active" even if another program already used the port. FTP and VNC now name this as the likely reason.

## 0.5.7570 (2026-12-28)

Focus: Stabilize. Network, USB and the start on real computers ([how releases follow each other](docs/releases.md)).

- **Network cables on Realtek adapters (RTL8168, RTL8111):** anyOS now takes the adapter over from the firmware completely and sets its buffers and flow control. Without that an adapter could receive an address and then stay silent. Tested with a model of the adapter, not yet with a real one.
- **Windows drivers, such as those for Wi-Fi, start on more computers:** Some firmware leaves its memory protection for devices switched on. anyOS now switches it off in an orderly way instead of refusing the driver, and Device Manager names the exact reason if something is still in the way.
- **Network cables on Intel adapters (I217, I218, I219):** anyOS refused an adapter that the firmware had left running, for example after an attempt to start over the network, or that offers remote management (Intel AMT), as in many business computers. It now takes such an adapter over as Linux does. This was checked on a real computer with an I219.
- **The computer answers over the network at once, also while nothing is going on.** With some adapters, such as Intel I219, a frame that arrived waited until a program on the computer used the network. On a real computer a ping from outside took up to 15 seconds.
- **A failing SATA drive is noticed.** If the first drive reported a device fault, anyOS took what it was writing for saved. Now programs get an error.
- Computers without UEFI can start anyOS from a drive that is not the first one.
- **Networks that consist of one address work**, as many rented servers have them. Until now anyOS sent no questions to the name server there, so that no web page opened.
- The system log now also contains what the kernel printed before the log service started.

- **A second screen shows everything at once.** Typed text, the blinking text cursor and other changes in a window on the second screen appeared only when something changed on the first one. The second screen now also draws only what changed instead of the whole picture.
- **The mouse pointer changes its shape on the second screen, too**, for example at the edge of a window. The new shape went to the first screen.
- **Menus, lists and dialogs open on the screen of their window.** With two screens they opened on the first one.
- **The menu of text fields speaks your language.** Cut, Copy, Paste and Select All were always in English.
- **3D graphics stay available after many programs have used them.** A program that had closed its 3D graphics kept a place until it ended. After 64 such programs no other one could draw.
- **Programs that draw with Vulkan no longer stop now and then** in a virtual machine with a graphics card. The program and the graphics card could wait for each other.
- **64-bit Windows games with Direct3D 11 use the graphics card** in a virtual machine whose card offers Vulkan. Until now the processor drew them. Without such a card, or if the card cannot do what a game needs, everything works as before on the processor. Direct3D 12 still uses the processor.
- **Windows programs can list the registry key with the program folders again.** Two entries in it had wrong names, so that setup and update programs could stop there. Existing systems are corrected.
- **Windows programs learn when the drive is full.** Writing and copying report a full drive instead of an unclear error, so that setup programs can say what is missing.
- **USB devices are addressed in the same order as on Windows.** Some devices only answer when they are asked this way. The installer keeps looking for its USB stick, and if it still does not find it, its message names the step that failed. Whether this helps on the computers where the stick was not found is not confirmed yet.
- **Remote Driver Assistance shows at the end which devices work.** The list stays until you confirm it, also after a restart. If the connection is lost, you can choose a wireless network in the same window. Its name and password stay on your computer.
- **Microsoft Excel can open workbooks through its Browse button.** Before, it stopped responding. Creating a blank workbook still does nothing without a signed-in account.
- **File dialogs understand a typed folder or path.** A folder opens, a full path is used as it is, and a folder that does not exist gives a message instead of a file in the wrong place.
- **32-bit and 64-bit Windows programs see the same system settings in the registry**, as on Windows. What 32-bit programs stored there earlier is taken over once. If you go back to an older version of anyOS, its 32-bit programs see their settings from before the update, but not what changed since.
- **Windows programs in the Terminal can react to Ctrl+C and to the closing window**, for example to finish and save. Without that they end, as on Windows.
- **App Store:** KDevelop, GNOME Builder and VLC for Linux are marked as tested. With the two development environments the App Store also installs the compiler and the tools they need to build a project.
- **Planned tasks (`crontab`) get all of their arguments and start at the next minute.** Before, the first argument was lost, and new tasks waited up to five minutes. `crontab -e` opens the list of tasks instead of an empty file. `crontab -r` and a new list really remove the earlier tasks.
- **`acargo` can load crates again.** It stopped with "LibZip not loaded" as soon as a program used a library from crates.io.
- **Updates say how much space is missing.** If a system update does not fit, Settings and `sysupdate` name the amount before anything is downloaded.
- **`tar` and `zip` keep the folders of the names you give them.** Until now, only the last part was stored, so two folders with the same name became one and files could get lost. Both also return an error if a file could not be added.
- **File manager `ac`:** editing opens the chosen file instead of an empty one.
- **Terminal:** Ctrl+click on a web address opens it in Surf again.
- **Some Linux programs that come as one single file can start other programs again.** This affects programs that were built with the C library musl, for example many written in Rust. Before, starting failed with "Function not implemented".
- **The administrator has `Documents` and `Downloads` right after signing in.** In 0.5.7339 they only appeared when the Finder or Surf was opened, and the Finder showed them in its sidebar the second time.
- **Long downloads in Windows programs no longer stop after 30 seconds.** The limit now counts only while no data arrives.
- **Windows programs that delete files through the modern C++ library work.** Before, the deletion failed with "The request is not supported".
- **For developers:** a change in a shared library now rebuilds every program that contains it, also in a build folder that already exists. Before a release, `scripts/check_built.py` stops if a program is older than its sources.
- **Mac programs that start helper processes no longer stop now and then.** If the program did other work at the same moment, the helper could wait forever, and the program with it.
- **Saved passwords no longer get lost after a disk error.** A password that could not be read for a moment counted as missing, and some programs then replaced or removed it. AnyZilla, Calendar and anyOS Studio keep it now, and one damaged Wi-Fi password no longer hides the others.
- **Krita for Windows starts**, and you can paint, save and open pictures.
- **The installer shows what is wrong if a notebook's keyboard or touchpad does not respond.** The page appears by itself after 20 seconds without any input and disappears as soon as something arrives. With a USB mouse you can open it under `Tools`, `Keyboard and touchpad`. A photo of it helps to find the cause.
- **The start of touchpad and keyboard follows the firmware of notebooks more closely.** This can help on notebooks where the keyboard or touchpad did not work. The touchpad controller could get an address that the computer does not forward, and the keyboard controller got commands for a mouse port that it does not have. Checked with models and in a virtual machine, not yet confirmed on the Lenovo LOQ or any other notebook.
- **On some notebooks the firmware can now finish setting up the controller for keys, battery and lid.** anyOS made the registers it needs available too late. Checked in a virtual machine so far.
- **New driver part for the wired network of many computers from 2011 to 2013** (Intel 82579, in business notebooks and desktops of Dell, HP and Lenovo, for example). Checked against a model of the chip only, not on a real computer yet.
- **Touchpads of small notebooks from 2016 to 2020** with Intel Celeron and Pentium (Apollo Lake, Gemini Lake) may now be found. Not yet checked on such a notebook.
- **USB works at every socket of older computers.** Computers from before about 2015 have several USB controllers of the same kind, and anyOS only used one of each. A device plugged in while the computer runs can also no longer block all of USB on the oldest kind of controller, and plugging in very often no longer uses up the addresses. Checked in a virtual machine with six controllers.
- **USB keyboards and mice may now work on computers with the first Intel Core i processors**, from about 2009 to 2012. Their USB sockets are behind a built-in hub that anyOS could only use for fast devices such as sticks. Also corrected how anyOS hands transfers to USB 2 controllers that can address more than 4 GB. Checked against a model of the controller and the hub, not yet on such a computer.
- **USB 3 sockets of computers with Intel chipsets from 2012 to 2015 may now reach USB 3 speed.** They belong to the older USB 2 controller until the system hands them over, which anyOS did not do. Checked against a model only.
- **The editor Geany for Windows works** from the setup to the icon on the desktop. Other Windows programs made with GTK should benefit too: letters no longer appear as boxes, shortcuts such as Ctrl+A work, and their windows for opening and saving files appear.
- **Windows programs written in Go start** instead of ending with an error at once. In 64 bit they can also work with files and folders and start other programs. Network connections do not work yet.
- **Pipelines in the Terminal show the errors of every program.** In `a | b`, errors of `a` went into the input of `b` and could get lost. `2>&1` and `>&2` work there too, and Ctrl+C ends all programs of the pipeline, not only the last one.
- **`$(command)` runs only once.** As an argument of a program it ran twice. Its errors are now shown and are no longer part of the value.
- **Windows programs know the keys of your keyboard.** Programs that ask for keys by their place mixed up Y and Z with German and Swiss keyboards, and signs with Swiss and French ones.
- **Windows programs learn why another program has crashed**, also when a 32-bit program asks.
- **Changes in the Web Manager take effect when they are saved.** Until now a disabled or deleted site stayed reachable until you chose "Reload".
- **The VNC server ends lost connections at once** instead of trying to use them for a long time.
- **Forger:** worlds and stories of the campaign can be deleted: with the bin beside them in the list, or with the delete key. The game asks before it does.
- **Forger:** lakes and rivers mirror the real trees, houses and shores around them, also those on the far side, instead of rough blocks. This needs a graphics card with 3D; with ray tracing the water stays as it was.
- **Safer keyring:** if a saved password cannot be removed, the program says so. A message after signing in tells you if the keyring cannot read its key; anyOS never makes a new key while saved passwords exist.
- **Installed Mac programs keep their passwords in the anyOS keyring.** Before, they were forgotten when the program ended. Each program only finds its own, and each user as well.
- **Surf runs WebAssembly**, the format for fast programs within pages. Code that runs often becomes machine code. Vector instructions (SIMD) and threads are still missing, so some programs do not start yet.
- **Surf:** the sign-in page of Discord appears, with the code for signing in with a phone. Before, it stayed blank.
- **Surf:** pages can encrypt and sign with RSA keys (`crypto.subtle`), as for sign-in and encrypted messages.
- **Surf:** pages can use the databases of IndexedDB and the Cache storage. Both are empty again after the page is closed.
- **Surf: buttons on very simple web pages work.** On pages without any script of their own, commands written directly into a button or into the page did nothing.
- **Java programs on the Linux side read files completely.** Some took a file for empty, because they were told that nothing is left to read in it.
- **Transfers to slow receivers are complete.** If the other side paused for more than a second, parts of a file could be missing. This affected the web server, the FTP server and other programs that send much.
- **The web server answers several visitors at the same time.** Until now a slow visitor kept all others waiting.
- **FTP reports a transfer that was broken off as broken off**, on the server, in AnyZilla and in `ftp`, instead of as complete. Uploads and downloads also survive pauses of the other side.
- **Connecting to a server that answers and closes at once works reliably.** Programs sometimes waited in vain, for example for the file list of an FTP server. Linux programs could stand still for good.

## 0.5.7339 (2026-12-28)

Focus: Extend. More Windows, Mac and Linux programs work, and more games ([how releases follow each other](docs/releases.md)).

- **Downloads of the administrator stay after a restart.** The account of a new installation had no folder for them, and Surf suggested `/tmp`, which is emptied at each start. It now has `Documents` and `Downloads`, too.
- **Menus of many Linux programs open with the mouse again**, such as in VLC, KDevelop and Mixxx. Every click arrived twice, so the menu closed at once.
- **Windows programs made with Qt 6**, such as the password manager KeePassXC: text no longer appears as empty boxes, the main window is no longer empty, and they can save.
- **Audacity 4 for Windows starts.** You can create sound, play it, save a project and export it.
- **Windows programs that still had files open when they ended could block the whole system.** Nothing could be read or written until a restart. This also was why the main window of Microsoft Teams stopped answering after its sign-in window was closed.
- **Windows programs that sleep without an end no longer keep a processor busy.**
- **Windows programs can record from the microphone.** anyOS asks first and names the program. Until you allow it, and after you refuse, the program only gets silence. OBS Studio for Windows recorded a test tone this way.
- **Windows and Linux programs can record what the computer plays**, such as the desktop audio in OBS Studio. anyOS asks for this separately.
- **Video Player plays the sound of videos.** The picture follows the sound, and the controls have a button and a slider for the volume. The up and down arrow keys change it, too.
- **Windows programs made with Qt**, such as OBS Studio: dialogs open in the middle of their window, and the white edge at the right and at the bottom is gone.
- **Questions about the microphone, the camera or the screen stay open** when the program that asks brings up its own window. Before, the question closed at once and only a small dot remained.
- **Question for rights:** an app that you installed only for yourself is no longer called “not installed”. The question names its folder.
- **Forger:** pasture gates can be opened. Until now they stayed shut, whatever you did. Your helper opens doors and gates on its way and shuts them again behind its back, so that no animal runs away. Doors sound from where they are, whoever moves them.
- **Forger:** animals on a rope no longer hop on the spot beside a fence, and turn around where the rope ends. Helpers, villagers and other players put their feet down when they stop, instead of standing with one leg in the air.
- **Forger:** sand, grass, rock and snow run into each other softly also where three of them meet. Before, there were hard zigzag edges on slopes.
- **Forger:** where a cave comes to the surface in the desert, the sand runs down into a hollow. Before, there were sharp triangular holes.
- **Forger:** nobody walks through trains any more, and animals, villagers and helpers go around them. A moving one pushes you aside, you can ride on its roof, and whoever gets off stands on the platform or beside the vehicle.
- **Forger:** things that were dropped tip over and lie flat on the ground, also on a slope. Before, they hovered above it on one edge.
- **Forger:** tufts of grass are made of slim bent blades in the colour of the meadow. Before, they were a few broad dark leaves.
- **Forger:** people, villagers and helpers leave footprints in snow, sand, earth and grass. In snow they stay until new snow falls, grass gets up again soon. Prints of animals are dents in the ground now, not reddish marks on top of it.
- **Forger:** froth on rivers is made of small round bubbles that drift apart and burst. Before, it was pale rectangles.
- **Forger:** trees have single leaves and twigs. The closer you come, the more of them stand out of the crowns, the light
  runs around a crown without hard edges, and a spruce ends in a point. Needs a graphics card with 3D.
- **Forger:** cacti beside steep slopes are no longer drawn as cubes with a hole below them, temples in a slope keep
  their edges, and twigs that lie on a slope have no gap any more.
- **Forger:** layers of sandstone run level around a slope instead of meeting at hard angles.
- **Forger:** snow, grass and earth creep over the edge of the old paths in the villages. Before, they ended there in straight lines. What you pave yourself keeps its edges.
- **App Store:** 112 more Linux programs that were tried in anyOS are marked as tested, with a description and what does not work. Among them are Krita, OBS Studio, FileZilla, Geany, Meld, Warzone 2100, Battle for Wesnoth, Ardour, LibreCAD and Shotcut. 142 Linux programs are marked now.
- **Dock and menu bar:** programs with a long name show their icon and their
  name again.
- **Linux programs:** Battle for Wesnoth and other programs that start through a
  shell now appear in the applications.
- **Forger:** very steep rock faces no longer show dark jagged stripes. In rain and snow they get wet and white like the land around them.
- **Forger:** the walkers of the night keep away from light and fall to dust in it. A torch in the hand drives them off as well. They no longer enter houses, not even through an open door, do not strike through walls, notice you from less far away and lose interest after a while. The first nights of a world bring only a few of them, and they strike less hard. Who was struck down is left alone for half a minute.
- **Forger:** food on the spit and the wood that is left in a campfire are saved with the world. In narrow tunnels the outside view changes to the seat instead of ending up inside the car. During the campaign, the line with the keys also names J for the diary.
- **Forger:** with a graphics card, shadows reach 76 blocks instead of 42, and 110 with the shadow quality "Sharp". "Soft" and pictures from the processor stay as they were.
- **Forger:** gravel and sand on steep slopes and walls, above all under water, are no longer drawn out into long streaks. The net of sunlight on the bed of a lake fades on upright walls instead of running down them in white lines.
- **Forger:** a hint that is given again replaces the same one still on the screen, so the keys no longer stand there twice after boarding a raft.
- **Forger:** the sandy shore of a pond you build runs up to the blocks around it. It no longer drops to the bed in sharp points where something built stands beside the water. Upright walls of sandstone and rock run into each other softly, and sandstone there no longer looks like grey rock.
- **Forger:** single dark triangles no longer stand out on steep mountains, and the ground at the foot of a tree gets as light, wet and white as the land around it. Both counted as lying under a roof.
- **OpenGL programs** can ask for a larger shadow map with `gl_shadow_set_map_size` (1024, 2048 or 4096). A processor stays at 1024.
- **More files open at once:** Linux programs that ask for it can have 8192 files open instead of 1024. Programs with very many files leave some to the others.
- **Installing Linux programs:** the question for an administrator names the packages.
- **Question for an administrator:** its window grows with the scale of the display. Before, it stayed tiny at 200 %.
- **A double click opens Linux downloads.** A `.deb` package is installed with everything it needs, an AppImage or another Linux program starts, after a window has asked you. For `.rpm` packages and programs for other processors the window says why they cannot be used. Documents from your own folders cannot be opened with Linux programs this way yet.
- **Linux programs on an installed anyOS have sound over PulseAudio and all their symbols in the menu bar.** Before, programs that play only this way, such as Ardour, had no sound, and programs that know only the newer kind of symbol had none in the menu bar. The reason: the installer copied the helpers of anyOS for this without the right to run them. An update repairs this on existing installations, too. From now on, updates also bring new versions of these helpers; before, only a new installation did.
- **Linux packages no longer replace files of others whose names differ only in capital letters.** With GnuCash, for example, a package came along whose command `HEAD` replaced the command `head`. The next installation of a Linux program brings a lost `head` back.
- **More Linux programs tried on an installed anyOS:** Ardour, Hedgewars, KStars, LibreCAD, MeshLab, Mixxx, PrusaSlicer, SolveSpace and SuperTux work. FlightGear needs a graphics card. LyX and Rosegarden start only in part; the compatibility list says why.
- **Linux programs offer your Linux home folder for saving.** Kate and other programs with options in their start command began in the folder `/`, where nothing can be saved.
- **More Linux programs appear in the launcher**, such as Stellarium. Before, they were installed but had no icon there.
- **Surf:** pages with many scripts work a little faster, about 3 % on average over the 20 parts of the Speedometer 3.1 benchmark. jQuery and two other parts gain 5 to 7 %, several gain nothing. This was measured with the engine of Surf on Linux, not within anyOS.
- **Surf:** scripts that ask a piece of text for the element beside it get the right answer after they have moved it.
- **Surf: pages where programs are downloaded.** We tried about 70 of them, such as those of Firefox, Steam, VLC and LibreOffice, and corrected what was broken: columns that were too narrow, headers that fell apart, pictures that did not change.
- **Surf:** downloads that a page starts through a hidden frame are saved, as on the page of HandBrake.
- **Surf:** scripts without semicolons work when a line ends with `return`, `break` or `continue`. Surf read the next line as part of it. Some scripts did not start because of this, others gave wrong results.
- **Surf:** questions about cookies made with Cookiebot stand in the right place and have the right height.
- **Surf:** rules that a page writes for one other browser only, such as the Internet Explorer, no longer apply. They made boxes too large.
- **Surf:** the small arrow behind a link stands at its end when the link goes on in the next line, as on the pages of MDN.
- **Surf:** the download page of Node.js works. Scripts with private fields in classes failed when a class called its parent in a certain way.
- **Surf:** parts of pages that load later find each other again. Scripts did not see elements that another script had added a moment before, so advertisements came twice or menus were cut off, for example at Notepad++.
- **Surf:** texts in tables of very old pages have their proper size, for example at 7-Zip, and progress bars cut with `clip-path: rect(…)` show how far they are.
- **Surf:** pages that send you on with `window.location = …` now do so. Until now you stayed on the empty page in between, for example at the download of Godot.
- **Surf:** questions about cookies made with TrustArc show their text and their buttons, as at Oracle and MySQL. They were empty.
- **Surf:** pages that wait until a script of theirs has been loaded go on now. Surf reported this only for scripts that other scripts had added.
- **Surf:** pages that use the icons of Font Awesome with React work, such as the one of the Heroic Games Launcher, and so do the pages of LMMS and Microsoft Learn.
- **Surf:** icons and logos have their proper size and place on more pages, among them those of LMMS, OBS Studio and PeaZip.
- **Surf:** the page of IrfanView has its wide layout. Surf skipped rules for wide windows when a comment stood inside their condition.
- **Surf:** background pictures that fill their area are sharp. They were kept too small when they were wider or higher than the area.
- **Surf:** pictures and texts that a page centres by half the height of a flexible column sit in their place, and pages that use the old name `-webkit-flex` show their menus. Seen on the download page of Opera.
- **Surf:** pages with very large scripts no longer close the tab or mix up names. The download page of Discord did.
- **Surf:** an error in an `async` function of a page no longer stops the code that called it. The download page of TeamViewer showed an error message because of this.
- **Surf:** text that a page has made transparent is no longer visible, and half-transparent text is paler. This removes stray marks beside headings.
- **Surf:** style rules for one language apply, and tables that a page has centred keep their text on the left.
- **Windows games with Direct3D 11 in 32 bits** get their own graphics path. It uses a virtual graphics card with Vulkan, or the processor when there is none. Before, only 64-bit programs had Direct3D 11 with shaders. The PSP emulator PPSSPP runs this way. We tested it with a virtual card and without one, not yet with a real graphics card.
- **Windows programs that prepare text in the background** show it. Before, labels stayed empty or had coarse letters when the part of the program that draws them had no window of its own. Text in recordings of OBS Studio for Windows is smooth now.
- **The system log is complete.** Messages of the kernel no longer stop shortly after the start.
- **Remote Driver Assistance:** the developer can ask for more details about a device during a visit, such as how the firmware describes a touchpad. **This version still only reads and does not try any drivers.** Trying drivers is built and comes with a Testing version: each driver is signed for one visit and one device, and if the computer crashes, it starts again without that driver. A visit now ends after five restarts in a row without a connection to the developer, no longer after five restarts altogether, or after ten crashes. If anyOS itself stops during a visit, the computer starts again by itself.
- **Connections after a crash or a loss of power** no longer wait ten seconds. The other computer still had the old ones open, and anyOS began with the same port numbers again. It now begins with a random one.
- **One clipboard for Linux programs and anyOS.** What you copy in a Linux program can be pasted in anyOS, in other Linux programs and the other way round, with its formatting where the program offers it. It stays after the Linux program was closed. Linux programs see what you copied elsewhere only when you turn to them, not in the background. Passwords that a password manager marks as such stay out of the clipboard history. Pictures go between windows of the same Linux program only, and texts over 64 KB stay in Linux.
- **Asking for the time no longer holds up the other processors.** anyOS read the slow hardware clock each time a program asked. It now uses its own clock, which it sets when it starts, when it wakes up and through the network.
- **USB sticks and other USB 2 devices are found on more computers.** The driver for USB 3
  controllers asked a device its first question without the pause it needs after it got its
  address. It now waits, asks again, and then asks in the way Windows does.
- **Computers with little memory stay usable after programs with many threads.** The memory of a
  thread's kernel stack is free again as soon as the thread has ended. Before, the kernel kept it
  until the next start, and new programs could fail although hardly anything was running
  ([#2390](https://github.com/brianmayclone/anyos/issues/2390)).
- **Windows services stay in the background.** A window of a service no longer appears on the desktop, where it could take what you type.
- **The setup of Microsoft Office shows its progress** and says when it is finished. Started by an administrator from the Terminal of another user, it stayed invisible before.
- **Word and PowerPoint open documents through "Browse".** The dialog to choose a file did not appear before, without any message.
- **Word no longer closes by itself** after a click on "OK" in the dialog about its new look, which every new user sees at the first start.
- **Files survive a power failure.** If the power goes while anyOS writes, a file has its old or its new content. Before, files could show parts of deleted ones or lose their end, and folders could be damaged. What a program wrote in the last seconds without saving it for good can still be missing. In rare cases a little space stays marked as used although no file needs it. Not covered yet: a power failure at the very moment a file is renamed, and files with several names (hard links) if a name is longer than 210 characters or another system wrote it.
- **Used USB sticks** no longer look full although there is room on them. When a program closes a file on a stick, anyOS begins within about a second to bring it there completely. Please still eject the stick before you pull it out.
- **WinMerge, Notepad3, HandBrake (command line) and DB Browser for SQLite work** as Windows programs. WinMerge compares and merges two texts, and DB Browser creates a database.
- **Saving under a new name works in Windows programs made with Qt.** They did not accept a file that did not exist yet.
- **Windows programs draw overlapping parts of their windows in the right order.** Text fields such as that of Notepad3 stayed empty before. Several programs also close without an error now.
- **7-Zip works as a file manager.** It shows its menus, folders and files with icons, sizes and dates, sorts by a click on a column, and closes without an error. Other Windows programs with such lists gain from this as well.
- **Windows programs with C++ errors inside of each other** no longer end at the first one.
- **Windows of Windows programs:** a window that moves while it opens no longer looks one title bar higher than it is. Clicks went wrong until then. Programs that restore the place of their window have their menu in the menu bar.
- **Windows installers from a download:** a `.msi` package asks before it installs and says when it is done, and that of PuTTY no longer counts as damaged. If a Windows program cannot start because the download is incomplete, the file is damaged or it is made for another processor, a message says so.
- **Files open with installed Windows programs.** The file types that a program registers appear in *Open With* and in the Finder, and go away when the program is removed. Your own choice for a file type stays.
- **Notepad++ and 7-Zip look complete.** Tool bars with their pictures, status bars and address fields of Windows programs are shown as on Windows, and the entries of tool bars explain themselves under the pointer.
- **More 64-bit Windows programs start.** Programs built with MinGW find about 230 more functions of the old C library (`msvcrt.dll`), and they can write files through it.
- **VLC for Windows plays videos.** The portable 64-bit player shows the picture in a window and in full screen, and plays the sound without gaps.
- **Full screen and keys in Windows programs.** A picture or web page that a program keeps in a window of its own stays visible in full screen. Ctrl, Shift and Alt no longer hang after a file dialog.
- **Windows programs in scripts:** `wxe run tool.exe < in > out` no longer writes the input into the output, and the output is exactly what the program writes. `wxe run` ends with the exit code of the program.
- **Windows console programs read lines** as on Windows. 32-bit programs could not ask for input before.
- **Windows programs ask for folders.** Buttons such as *Browse...* in installers and in 7-Zip open the dialog of anyOS for a folder. The dialogs for files begin where the program wants, show the file types it can read and take several files at once.
- **Windows programs let you choose fonts and colors.** The buttons for a font or a color, as in PuTTY and Notepad++, open a dialog with a sample. Texts that are too long for their place end with dots.
- **Double clicks reach Windows programs.** Many of them, such as 7-Zip, only selected an entry before instead of opening it.
- **Windows programs open documents and folders.** A text file opens in the program that is set for it, a folder in the Finder. Programs that registered their own file types are started for them.
- **Enter and Escape work in the text fields of Windows programs.** Enter presses the default button of a dialog, and in the address field of 7-Zip it opens the folder. Escape brings back the old text there or closes the dialog. After a click into a field, Tab goes on from this field.
- **Windows programs get Windows paths** from the dialogs for opening and saving, such as `C:\Notes\a.txt`.
- **Windows programs notice changes in folders** that they show.
- **Setup programs mark the path field.** 32-bit programs learn when their own `SetFocus` moves the keyboard focus.
- **Git for Windows works.** The original `git.exe` creates repositories, commits, compares and shows the history. Other programs from the Unix world gain from this too, because Windows programs now write text files, append to files and set permissions as they expect.
- **Older Windows programs talk to each other.** 32-bit programs reach the windows of other programs. The uninstallers of many programs reported an error at the end although everything was removed.
- **More Windows programs written in Delphi start.** Pictures that belong to their windows are loaded, as in the window of Inno Setup itself. Its installers also set the name for the taskbar in a shortcut without an error.
- **PuTTY works as a terminal.** The window stayed black before. Windows programs now also draw fonts such as Courier New and Consolas with characters of the same width, so columns line up.
- **Terminal:** a command that failed stops a chain with `&&`. Before, `cd folder && rm *` went on in the wrong folder when the folder was missing. `$?` holds the real result, also after `ls` for a missing file.
- **Terminal and scripts:** Ctrl+D ends the input of every program, for example of `cat > note.txt`. When `lxe apt` or `apkg` asks whether to go on, it means no. A program whose output goes to a file can still ask for input. A Windows program starts by its path alone, such as `./tool.exe`.
- **anyOS Studio, debugger:** if a program crashes while it is being debugged, Studio says why in words.
- **More Mac apps start:** Thunderbird, Krita and Prism Launcher. VLC no longer fails at its first start.
- **Mac apps and your files:** Mac apps are offered for the documents they can open, such as DaVinci projects. If the app already runs, the document opens there. An app that lies unpacked in a folder can be installed with a double click.
- **Mac apps for Apple processors:** apps that ask which parts of their memory are loaded no longer damage their own data. Apps made of several processes no longer wait forever after they sent very many messages at once.
- **Mac apps:** a request that the desktop cannot fulfil no longer closes the app, and a question beside an open file dialog can be answered.
- **Mac apps for Apple processors:** text and buttons that belong in the middle or at the right edge are there. The two were swapped before.
- **Mac apps:** apps built with Electron load pages from the internet. Before, their network part found no server and gave up each secure connection.
- **Mac apps from makers without an Apple certificate:** some of them, such as QOwnNotes, were refused as changed although they were complete.
- **Long paths:** files in deeply nested folders can be copied, renamed and deleted when their path has more than 256 characters. FreeCAD for Mac could not be installed because of this.
- **Mac apps:** lists to choose from open in apps built with Electron and in browsers. Before, a click on them did nothing.
- **Mac apps:** messages show their warning, stop, information or question sign. In many apps the place was black.
- **Mac apps:** a file that an app wants to show opens its folder in the Finder. If an app asks to open a program, the Finder asks you first.
- **Mac apps with a protected part, such as browsers:** that part can reach the internet if the app allows it, but neither this computer's own services nor its network settings.
- **More Mac apps:** Shotcut, LosslessCut, MarkText, Joplin, QOwnNotes, VSCodium and draw.io work in anyOS: videos were cut and exported, texts, notes and diagrams written and saved. The App Store has them. VSCodium needs 8 GB of memory.
- **OBS Studio for Mac records:** version 33.0.3 records video files with their sound and the microphone, after anyOS has asked you. Text stays invisible, and the screen, windows and cameras cannot be recorded yet. The App Store has it beside the Linux version.
- **Mac apps:** lists and menus of apps built with Qt react to the mouse, and their windows with 3D or video show a picture. Warnings have their text and buttons.
- **Mac apps:** apps built with Electron, such as draw.io, no longer end with an error when you quit them with the keyboard.
- **Games made with Unity:** Windows games that wait for the screen in the older way show their picture. Alex Kidd in Miracle World DX from Steam stayed grey before. Games with the overlay of Steam no longer end when they look for input devices. (#2437)
- **Microsoft Teams no longer crashes on its sign-in page.**
- **Windows games:** Age of Mythology: Extended Edition from Steam starts and plays, with saving and loading. In our test in a virtual machine with a fast graphics card it reached 16 to 31 pictures per second at 1920×1080, depending on the map.

## 0.5.6915 (2026-12-27)

Corrections for 0.5.6893. This version stands outside of the cycle of releases ([why](docs/releases.md)).

**If this computer was updated before,** the update to this version is still installed by the
old one and can stop near the end with "Check free space and write permissions" ("storage" in the Terminal). Your system then stays as it was. Open the
Terminal as administrator, enter `rm /boot/System/kernel.bak` and start the update again. Later
updates no longer need this.

**Android apps still cannot be installed**, except for the game Orbit. See 0.5.6893.

- **Windows games with Direct3D 9:** black spots no longer flicker on figures. They were visible in Back to the Future: The Game.
- **Surf:** pages built with Lit and similar libraries show their contents again. In 0.5.6893 parts of them stayed empty, because private members of a class were not found inside of template strings.
- **Surf:** in the list of downloads the whole line opens the file, not only its name. Saved web pages find their pictures and links when file names contain spaces or signs such as `#`.
- **Windows installer packages (`.msi`):** packages that look in several places for an earlier installation can be installed, such as the official one of 7-Zip. They go into the folder of that installation. If a package cannot be installed, only one message appears, and it says whether the file is damaged, a function is missing or another version is there.
- **App Store without the Android system files:** Android apps are no longer offered there. Before, a few could be installed in a limited mode that lost their data, among them the authenticator Aegis. What is installed already still opens.
- **Scripts:** `cd` accepts variables, also with blanks in the name (`cd "$folder"`).
- The first Linux program from the App Store asks for the administrator once. The answer covers setting up LXE and installing that program.
- **The second update in a row no longer fails for lack of room.** anyOS keeps the kernel from before an update on the small boot volume. There was no room for a third one, so the next update could stop after the whole download. anyOS now removes the older copy first, and checks the room before the download.
- **VirtualBox:** the position of the mouse can no longer get lost because the compiler moved memory accesses behind the command to the virtual device. We found this in the finished kernel and did not measure it in VirtualBox.
- **The screen after a crash is visible in every virtual machine.** With the graphics of QEMU and VirtualBox, it could be drawn into the hidden half of the memory of the card.

## 0.5.6893 (2026-12-27)

Focus: Stabilize ([what that means](docs/releases.md)).

**Known problem: Android apps cannot be installed in this version.** Only the game Orbit
is included. The Android system files stay out of the published versions until their
licenses are settled. Computers that get this version as an update keep older files, which
this version no longer maintains.

- **A double click opens downloads with the right part of anyOS.** Windows programs, macOS disk images and packages start with their layer, from the Finder, the desktop, the search and the downloads in Surf. If something cannot be opened, anyOS says why. Files that anyOS does not know ask for a program, and "Always use for this file type" is remembered for each user. Settings has a new page "File Types" where you see and change all of them.
- **Every user has the folders Documents and Downloads.** They are created when you sign in and come back if they were deleted. Only you can read them.
- **Remote Driver Assistance, first part:** if a device does not work with anyOS, a developer can give you a ticket number for this app. After you agree with your password, the computer signs out and sends its list of devices and its system messages, encrypted, over the internet. It goes on by itself after a restart, and *End* stops it at any time. Names, serial numbers and network addresses are removed, and nobody sees your screen or your files. **This version only reads, it does not try any drivers yet.** Without a ticket the app does nothing.
- Programs that start others while memory is short no longer give them empty pages.
- A file that is removed while a program still has it open never shows the content of another file.
- **Settings survive a power failure.** If the power goes while anyOS saves, the last change is there completely or not at all. Before, the file with all settings could be damaged, and services no longer started. If the file is damaged for another reason, anyOS starts with a copy of an earlier start and tells you.
- **A power failure during an update does no harm any more.** An interrupted download is cleaned up, and an update that had begun to replace files is finished at the next start. Before, every later update said "Another update is already running".
- **A full disk no longer costs you a file.** If a program cannot save, the old file stays as it was. Notepad, Paint and anyMail say that the disk is full, and commands such as `ls > file` and `dd` report the error instead of success.
- **Scripts and `sh -c`:** a command that failed is recognized as failed (`$?`), `sh -c` takes several lines and loops, quoted text can go over several lines, and long variables no longer end the shell.
- **Commands:** `grep` understands patterns such as `a|b`, `^start` and `[0-9]`, tells with its exit code whether it found something, and refuses options it does not know. In scripts, `"$?"` in quotes has its value and a command may come from a variable. `reboot --help` and `shutdown --help` show their help instead of switching the computer off.
- **anyOS Studio, running programs:** the last lines of a program's output are no longer lost, and long output does not slow down the window. If a program crashes, Studio says why in words instead of a number.
- **anyOS Studio, debugger:** *Step Over* goes to the next line with one key press, also in Rust programs. *Step Into* at the start stops in the first line of your own program in Rust, where it showed nothing before.
- **Surf remembers what you chose on a website**, also after you close it: sign-ins and answers to cookie notices stay until they expire. Before, some pages asked again on each visit. *Delete Website Data* in the settings removes all of it. The notices of Commerzbank, Vodafone, Aldi Nord, DKB and the Bundesagentur für Arbeit, which were missing, appear.
- **Surf, web pages:** pages that choose their look with *true* and *false* now get both. The switches of MediaMarkt and Saturn were bare circles before. Pages that load many small program parts, such as those of ING and Aldi Nord, are complete.
- **Surf, tabs:** closing a tab while it loads no longer stops the pages in the other tabs. They stayed visible, but menus, buttons and notices did nothing until another tab was opened. More than 16 tabs also work now. A new tab is dark in the dark design.
- **Surf, sending files:** web pages can now ask for files, for example to attach something or to upload a picture. A dialog opens, also for several files, and shows only the kinds the page takes. Before, the file never reached the page.
- **Surf, going back:** a new page starts at its top, and *Back* returns to the place where you left.
- **Surf, cookie notices:** notices that a page shows in a protected frame appear, and the one of Netflix has all its buttons. Menus with a line below the entries, such as the one of GMX, are complete. So do the notices of GMX and WEB.DE, which lie in a frame inside a frame. The notice of Dropbox appears too: pages inside a page may now start large programs, which were cut off in the middle before.
- **Surf, signing in:** the sign-in page of Microsoft opens; it stayed empty before. The sign-in window of Pinterest is in the middle of the page. Pages whose programs wait for something to appear on the page now hear of it, and footers are at the bottom of pages that ask for a fixed height.
- **Surf, downloads:** files go to your *Downloads* folder unless you choose another one. If the folder is missing, it comes back. A second file with the same name gets a number, such as *Report (2).pdf*. A click on a finished download opens it like a double-click in the Finder, and asks for a program if none fits. Saved web pages and SVG pictures open in Surf.
- **Surf, moving parts of pages:** waiting circles turn, and notices that fade in appear, such as the cookie notice of angular.dev. Before, many of these stood still or stayed invisible. Pages whose symbols come from a font, such as Material Symbols, show the symbols instead of their names.
- **Symbols and letters:** signs such as ☰, ☐ and ✔, phonetic writing in dictionaries and Armenian or Georgian letters no longer show as empty boxes, in Surf and in all other programs. In Surf, the play buttons of news videos appear at once and not only after scrolling.
- **Copying and moving files in the Terminal** can no longer destroy a file. `cp` and `mv` notice when both paths lead to the same file, also through a link. An existing file stays as it was until the new one is complete, for example when the disk is full. When a folder moves to another disk, only what has arrived there is removed. Programs stay programs after copying, and all four file commands work inside linked folders.
- **Quick search:** a file that was found now opens. Before, nothing happened. If nothing matches, the search says so.
- **Files without a program:** opening such a file from the quick search or a mail now shows it in the Finder and asks which program to use, instead of doing nothing. The list starts at the top and names programs in your language.
- **Finder:** a single program file that does not belong to an installed program asks before it starts.
- **Windows keep a usable size.** They can no longer be made so small that only their buttons are left, and each program says how much room it needs. Windows of a fixed size, such as the Calculator, are no longer stretched when they are dragged to the edge of the screen or when all windows are arranged.
- **Finder:** fits into half of a small screen. Name, kind and size stay visible, and commands without room are in a menu at the end of the bar.
- **Finder:** a file stays selected when it gets a new name or when a copy in the background ends. Before, the file in the same row was selected, and Delete took that one.
- **Icon Browser:** shows all symbols while scrolling, not only the first 60, and uses the whole width of the window. They appear at once.
- **Service Manager:** the helper for virtual machines (`vdagent`) is no longer listed as failed on computers that do not need it.
- **Disk Usage** no longer offers the device folder.
- **Finder:** asks only once before it deletes something on a USB stick or a memory card.
- **Power button of the computer:** while anyOS starts, pressing it no longer puts the computer to sleep. If the start takes longer than a minute, it shuts the computer down, even if the desktop does not come up at all. On the sign-in screen it opens a menu with *Sleep*, *Restart* and *Shut Down*. The button at the top right of that screen opens the same menu, it switched the computer off at once before.
- **Settings, Devices:** a display shows the resolution it is set to now, not the one from the start of the computer. A mouse has its own symbol, and devices are numbered only if there are several of the same kind.
- **Tables:** in Event Viewer, Notifications, Clipboard, AMI Console, Config Explorer and the FTP settings, the column with the text takes the free width of the window. **FTP settings** say *Read and write* instead of `rw`.
- Calculator, Minesweeper, Mouse Test and the windows that install a program can no longer be maximized. Their contents stayed small in a corner.
- **AMI Console:** the selected row is readable in the light design.
- **Numbers:** About anyOS, anyBench and anySonar write decimals the way the chosen language does.
- **App Store:** at half the width of a small screen the apps stand in one column instead of being cut off.
- **USB sticks and memory cards with FAT:** anyOS can now write on them: create, copy, rename and delete files and folders on FAT12, FAT16 and FAT32, with long names. Before, it could only read them.
- **Memory cards** can be inserted, changed and pulled out while anyOS runs. Before, a card reader found only the card that was in it at the start. The write lock on a card is respected. Tested in a virtual machine, not on a real reader yet.
- **Card reader Realtek RTS525A**, found in many notebooks from 2016 on: anyOS reads SDHC and SDXC cards in it. Checked against a model of the chip only, not on a real computer yet.
- **VirtualBox and VMware, disks:** anyOS starts from disks behind the SCSI, SAS and VirtIO controllers of a virtual machine, and shows all further disks there. In VirtualBox the start hung with SCSI and stopped with an error for SAS and VirtIO. We tested this in VirtualBox and QEMU, not yet in VMware itself.
- **VirtualBox:** the mouse works without being captured. Before, every click landed in the top left corner.
- **Installing from a USB stick:** if a USB 3 port gets stuck at the start, anyOS now resets it and finds the stick. If the stick is still missing, anyOS no longer stops with an error. It says what you can do, waits, and goes on by itself as soon as the stick is there.
- **Drives in the terminal:** `ls /Volumes` shows the connected drives instead of an error.
- **Hardware, VMware:** VMware's original drivers for its virtual disks (PVSCSI) and network card (vmxnet3) now work. We tested them in QEMU, not yet in VMware itself.
- **Hardware, two drivers on one device:** anyOS no longer installs a second driver for VirtIO random numbers, memory and serial ports, which it serves itself.
- **Hardware, shared interrupts:** up to eight devices can now share an interrupt line instead of two. Before, the third one started but never answered, and the driver for SATA disks could cut off another device, such as the network card or sound. Mostly older computers and virtual machines are affected.
- **Hardware, slots for changing devices while the computer runs:** a device in such a slot is no longer switched off right after the start when the slot does not report it.
- **Virtual machines, VirtIO keyboard and mouse:** they work even when no other device shares their interrupt. Before, input could stay away completely.
- **Only programs start as programs:** anyOS now refuses text, pictures and other files instead of running their content.
- **Programs of anyOS are better protected.** They can no longer change their own code while they run, and their data can no longer run as code.
- **Files behind links:** programs of anyOS that write to a link now change the file behind it, as on other systems. Before, some of them replaced the link by a new file. The rights of the real file and its folder count, and a link never leads out of the area of a Linux, Windows, Android or Mac program.
- **File details in the Terminal** name the real owner: `ls -l` and `stat` showed your own account for files of the system. `ls -l` also shows links whose file is missing.
- **Names with quotes or backslashes** reach the commands of the Terminal unchanged. `head -5` and `tail -5` work.
- **Shell scripts:** a function may stand on one line, as in `f() { echo done; }`. Before, it was not recognized. Patterns of `case` can have quotes in the middle, as in `'my file'*`, and a quoted `*` or `?` stands for itself. `case` works on one line too, and wildcards can stand in every part of a path, as in `*/src/*.rs`.
- **Output and errors in the Terminal** can go to files of their own in one command, as in `make > out 2> log`, also with `<` and in each part of `a | b`.
- **Test drivers for AMD and Intel graphics** (start menu, *AMD 3D driver test* and *Intel 3D driver test*, shown only if the image contains the driver): the resolution can be changed in the settings while the desktop runs. Before, only the one from the start was offered. Another monitor can be connected as well and gets its own resolution. Checked with modelled cards, not yet on real ones.
- **Full resolution with AMD and NVIDIA cards:** anyOS starts in the resolution of the screen, also without a driver for the card. Before, only Intel graphics did, all others always started with 1024x768. Notebook screens up to 3840x2400 are possible. In virtual machines the start stays at 1024x768.
- **Notebooks with two graphics chips:** the settings no longer offer resolutions that do not exist when the firmware does not say which chip shows the picture. Choosing one confused the desktop. Intel graphics keep the picture of the firmware at the usual start, and the test of their copy engine only runs from the start menu. A new entry there, *Second graphics chip asleep*, lets an unused NVIDIA or AMD chip sleep to save power. Checked with modelled chips, not yet on real ones.
- **Text and buttons have a readable size on screens with many pixels.** Until you choose a scale yourself, anyOS takes one that fits the screen, for example 175% on a notebook with 2880x1800.
- **Changing the resolution:** the settings wait up to 20 seconds for a slow screen instead of reporting an error after five.
- **Back to the Future: The Game, episode 5** starts. A Windows function was missing for 32-bit programs, and Steam showed "Application load error".
- **Installers made with Inno Setup work.** Many Windows programs use such an installer. Before, it ended right after the start and installed nothing. The start of the installed program from the last page, its shortcut and the removal work as well.
- **Windows programs, small windows and fields:** texts and check boxes stand in their place when a program changes the size of its window, 32-bit programs paint their background, and low input fields have a clean round border.
- **Visual Studio 2026:** *Attach to Process* shows the running programs instead of closing Visual Studio.
- **Windows programs, certificates:** revoked certificates are also recognized when a certificate has expired as well or when another revocation list is not available. This applies to signed files and to servers.
- **Forger, playing together:** the connection is encrypted and can be protected with a password. A name belongs to the player who used it first on a server. An invitation contains the key of the server, so you know that it is the right one. If the connection breaks, the game connects again by itself for about a minute.
- **Forger, own servers:** `Forger --server` runs a world without a window, in the local network or on the internet, for up to 32 players. The file `server.conf` holds password, limits, rules and greeting, and `Forger --tell=stop` saves and ends it. Other orders send players away or keep them out. For the internet, your router has to forward the port. All players need the new version.
- **Forger, French and Italian:** the side stories of the campaign, the diary and the letters of the post are translated. Before, about 300 texts appeared in English.
- **Forger, saving:** a crash or a power cut while a world is being saved no longer damages it. The last saved state stays. The game goes on while the disk writes, and it tells you if a world could not be saved.
- **Forger, sleeping together:** players can sleep through the night together. Whoever lies in bed is seen there, and the night passes when enough players sleep. A server may set how many that are. Guests come back to their own bed after an accident, not to the first place of the world.
- **Forger, the campaign together:** guests see the tasks, talk to the people of the story, bring them things and give answers. All work on the same story, wherever they are, and an answer counts for everybody. A server without a window plays it, too: `story = yes` in `server.conf` or `Forger --server --story` begins a new world with the campaign. Everybody needs the same version of the game.
- **Forger, own servers:** a server keeps research, animals that belong to somebody, flasks, reactors, boilers, lifts and young trees when it ends. Before, they were gone after a restart. `Forger --tell=stop` ends the program in anyOS; before, it stayed after saving, and a new server could not start.
- **Forger, your name:** new players appear to others as *Player* with a number instead of the name they sign in to the computer with. You can change it when you join a game. Whoever has been on a server keeps their name.
- **Forger, open your world to others:** *Play together* in the pause now asks how many players may join, whether they need a password, and whether the game may be reached over the internet, which always needs a password. It shows an invitation to copy and who is there, and you can send players away. For the internet, your router has to forward the port.
- **Forger, supplies:** the bag always fits into the window. In a small one it gets wider, and what has no room is reached with the mouse wheel. Before, a low window cut it off.
- **Forger, figures:** people, animals and helpers were drawn inside out and showed their far side. Now one sees the near one.
- **Windows programs, files:** creating a file no longer fails now and then with "used by another program" while another program is only looking for that file.
- **Windows programs, windows:** PowerPoint and some other programs opened behind the window in front and had no icon in the Dock. Now they appear like any other program.
- **Windows programs, windows:** a large area inside a smaller window is now drawn completely when the program draws it in the background. Before, it stayed empty. A picture is also no longer dropped when the window answers late.
- **Microsoft Office:** the setup no longer ends with an error right after the start when the computer is connected to the Internet. Windows functions were missing that it asks for, and signatures are now checked the way the setup asks for it.
- **Microsoft Office:** the update program no longer ends with an error a few minutes after the start because a Windows function for network addresses was missing.
- **Windows programs for 32 bit can show web pages** in their own windows, as 64-bit programs already could. The launcher of Age of Empires II HD, for example, now opens instead of ending at once.
- **Age of Empires II HD starts through Steam.** 32-bit programs that Steam or a launcher starts could stay away without a message.
- **Windows programs, windows without a frame:** a color that a program declares transparent is now see-through for a whole window, and a whole window can be partly transparent.
- **Windows programs for 32 bit can open several dialog windows** at the same time. Before, a second one stayed away without a message, unless it belonged to a dialog that blocks its owner.
- **Windows programs, buttons with their own look:** text that a 32-bit program writes on such a button stays visible. Before, anyOS painted over it.
- **Windows programs, threads:** libraries now hear about the end of every thread, and a new thread calls a library only after that library has finished its start.

## 0.5.6640 (2026-12-27)

- **The sign-in screen appears sooner**, because preparing the parts for Windows and Android programs no longer comes before it. The services of the system are ready earlier, too, and programs in other languages than English start with less reading. Settings no longer waits for a window that is not there.
- **Windows programs, registry:** the registry now lies in one file for the computer and one for each user instead of many thousand small files. Frequently used entries stay in memory, up to a fixed limit, and changes are written together. In a virtual machine, installing Microsoft Office took 202 and 229 instead of 314 and 364 seconds. An existing registry is taken over at the first start of a Windows program. If you go back to an older version of anyOS, it sees the entries from before this update.
- **Microsoft Office:** the setup no longer ends with an error after it has installed everything without an internet connection. A Windows function was missing that it asks for at the very end.
- **anyOS Studio, large files and projects:** typing in a file with many thousand lines is as quick as in a short one, and undo keeps only what changed instead of whole copies of the text. A large folder opens without waiting for the search for names, which now goes on beside your work.
- **anyOS Studio, Git:** a single change of a file can go into the next commit while the others wait (*Code > Stage or Unstage Change at Cursor*).
- **anyOS Studio, Python:** hints and errors stay in the right place behind an emoji, and only the wrong name is marked instead of the rest of the line.
- **Emoji in editors:** what follows an emoji no longer overlaps it, and the cursor stands in the right place. In the Terminal, emoji such as ✅ take two columns and signs such as 🖥 one, as Linux programs expect.
- **anyOS Studio, call stack:** calls in libraries without source code are one line, *External Code*, instead of a list of addresses.
- **Programs start a little faster:** a program no longer waits 32 ms each time it sets its menu or copies something.
- **The pointer keeps moving** while the disk is busy. After signing in, or when a program or another wallpaper was loading, the whole desktop could stand still for half a second and longer on a slow disk.
- **Quick search right after signing in:** what you type now reaches it. Before, the Dock could take the keyboard while it started, and the search closed.
- **Windows programs, file names:** a name with characters that Windows forbids, such as `<`, `|` or an invisible control character, is now refused like in Windows. Such a file could make other programs close, as Visual Studio did once while debugging.
- **Older Windows games:** games with Direct3D 9 can write text on their pictures. In Age of Empires II HD, all texts were missing, and it did not start at first. For now, only the game itself runs, its launcher from Steam does not.
- **Windows programs for 32 bit** keep the texts that they drew last. A game that writes the same words in each picture no longer has to wait for them.
- **Windows programs, Visual C++:** a 32-bit program uses the runtime that its setup installed, as 64-bit programs already do.
- **Windows programs on .NET 5 and later are faster** when they create many objects, because they now learn how large the caches of the processor are. A small test program needed about 80 instead of 810 ms.
- **Windows programs start with less reading.** Before each start, anyOS read about 30 MB of its own system files to check them. It now does so when the system starts, and afterwards only looks for changes. Its settings now come with one request instead of about thirty, and two graphics libraries that wanted the same place in memory no longer have to be read twice.
- **Visual Studio 2026** opens again faster after it was closed: its start window took about 4.6 instead of 5.6 seconds in a virtual machine, with less than half as much reading from the disk. The first start after switching on is not measurably faster.
- **Frosted glass** behind menus, the menu bar and the Dock takes about a fifth of the processor time.
- **Moving a large window** takes less processor time, because its shadow is drawn faster: about 1.1 instead of 2 ms for each picture in our test without a graphics card.
- **3D programs of anyOS** such as Forger bring finished pictures into the window faster. Without a graphics card, this step took about 0.4 instead of 0.8 ms in a window of 1600x860.
- **3D programs of anyOS** draw through Vulkan if a graphics card does the work. This was tested in a virtual machine that shares an RTX 5090.
- **3D programs with many threads:** native, Linux and Mac programs no longer hang when very many threads prepare 3D graphics at the same time.
- **Android apps start with less work:** anyOS prepares the program code of an app once after you install it, in the background. In a virtual machine on a busy computer, the first start of 2FAS Auth then took 1.3 instead of 2.2 seconds (median of seven starts each). Smaller apps gain less.
- **Android apps for ARM64:** a part of an app could crash while the app was being closed. This no longer happens.
- **Android and Mac programs for ARM64:** translated code runs faster. In our measurements on a Linux host it needs 1.75 times as long as native code on average, before 2.9 times. The longer pieces of code it now translates at once take no longer to translate than the short ones before.
- **Mac apps:** some pictures that programs calculate with Metal had stripes and wrong colors, such as the previews of clips in DaVinci Resolve. They are right now.
- **Mac apps:** programs with Metal keep their working pictures in the memory of the graphics card.
- **Mac apps:** sorting, comparing texts and locks between threads are much faster, above all in apps for Apple processors.
- **Mac apps draw faster:** text appears many times faster because each letter is worked out only once, and areas, round shapes and pictures of another size take a half to a tenth of the time.
- **Mac apps:** an app for Apple processors no longer ends when it uses an address with a mark in its upper byte and has no handler for faults.
- **Windows games with 32 bits run faster and more reliably:** asking for a small piece of memory took about 800 nanoseconds and now takes 25, because it no longer calls into the system. Sound that is read slightly past its end no longer closes a game.
- **Setups with batch files:** Windows programs can run `.cmd` and `.bat` files and the commands of `cmd.exe`. Steam uses such a file to install a part of Visual C++ that games need.
- **Closing Windows games:** the close button ends games that before went on without a window.
- **Full screen:** a window that is larger than the desktop and then fills the screen no longer shows scroll bars.
- **Menu bar:** an open menu for network, sound, Bluetooth, keyboard or battery follows a change of the display scale. All have the same edge and shadow.
- **3D without a graphics card:** the processor works out each point of a picture faster. In Forger, water with reflections took 7 to 13 instead of 15 to 26 ms per picture in a virtual machine.
- **Forger, building on bridges:** the deck of an old bridge no longer breaks when you put something on it, such as a mast of the overhead line. An electric train keeps its power where the track goes down a step.
- **Forger:** land loads faster while you travel, because each piece takes about half as long to prepare. Drivers sit firmly in the cab of the high-speed train at any speed, with a desk before them. Two new side tasks of the campaign lead a wire over the main line and send you to the next stop in under four minutes.
- **More pages show completely in Surf.** Cookie notices appear on pages where they were missing, such as CHECK24, ADAC and welt.de. Pages that stayed empty open, such as bahnhof.de. Pictures, logos, columns and head bars are in their place on the pages of NDR, WDR, SWR, HR, BR, Penny and Lidl.
- **Pictures open faster**, in Surf and in every other program: JPEG pictures take about a quarter of the time, PNG and WebP pictures about half. PNG pictures with 16 bits per colour can be opened, and some black-and-white JPEG pictures are no longer garbled.
- **Terminal, security:** hidden input such as a passphrase or PIN stays hidden in a Linux shell. Before, it could be read in the window unless the line said "password". Other typing in a Linux shell no longer shows every letter twice.
- **Terminal, security:** the text of the window that the Terminal keeps for the next start can only be read by its user. It no longer contains what a program such as an editor shows on its own screen. The new version does not take over text saved by an older one, which could contain such input. Tabs, splits and folders are restored as before.
- **Linux programs:** links in folders that several programs change at the same time are followed more strictly. This makes the separation of the Linux base from the rest of the system safer.
- **Surf, pages closer to what their authors wanted:** long words and addresses break at the edge of their box if the page asks for it. Tables, buttons with icons and running banners have the right size, and pages such as BBC, stern.de, react.dev and GitLab can no longer be pushed sideways. On Wikipedia, some scripts that stopped with an error work again.
- **Surf:** the next page of the same website arrives sooner. Surf keeps the connection open for a minute, so the second page starts in about 95 instead of 230 milliseconds in our test.
- **Surf:** pages that change while they load, such as news sites, need less work for each change. The time for styles after small changes fell by about a third on faz.net and stern.de and by half on tagesschau.de, measured as processor time on a Linux host. Scripts also get their first answer about sizes two to six times faster there. Pages with nested style rules gain the most: github.com needs about a quarter less processor time per visit. Pages with pictures or carousels that move all the time, such as the Steam shop, copy far fewer styles for each frame.
- **Text in other scripts:** a page with Arabic or Chinese names no longer waits for the 10 MB of the emoji font. This applies to every program.
- **Programs are better separated:** a program can no longer reach window contents and messages of other programs, or press keys and buttons in their place. Remote control over VNC and RDP works as before.
- **Long sessions:** windows still open after a very long time without a restart. Before, a counter could run over.
- **Linux programs can record the screen:** a program such as OBS Studio gets the picture of the screen after you have allowed it. An indicator stays visible while it records, and you can stop it there.
- **Reading the screen needs your consent:** every program that wants a picture of the whole screen has to ask, as for camera and microphone. Only Screenshot and the servers for VNC and RDP do without.
- **VNC:** the server keeps the connection after the first picture, and the client follows when the resolution of the screen changes.
- **Settings:** the switch for the detailed kernel log shows whether it is on.
- **anyOS in a virtual machine:** the processors notify each other with less work for the computer below. In our measurement, a short message to a program on another processor and its answer take about 21 instead of 43 microseconds.
- **Linux programs with long commands:** a program gets all of its arguments, also if one is longer than 4096 characters. Before, the rest was cut off, which could break large builds.
- **Programs start with less work:** a program that brings no new settings no longer makes the settings service write to the disk at each start, and the log of that service no longer grows with it.
- **OBS Studio for Windows records:** version 33.0.3 starts and records a scene as MP4. Tested in a virtual machine after an administrator had installed it. On a busy computer without a graphics card, up to 9 percent of the pictures came late. Sound and camera do not work there yet, and other users cannot start it yet.
- **MKV and WebM videos** open in the Video Player with a double-click, for example recordings of OBS Studio for Linux. The Video Player still plays the picture without sound.
- **Windows programs that build their own shaders** find the compiler they expect (D3DCompiler_47). A copy that a program brings itself is still preferred.
- **Windows programs and languages:** programs can ask for the German, British or American way to write numbers. Before, some of them ended with an error.

## 0.5.6435 (2026-12-26)

- **VNC:** Return, Backspace, the arrows and the function keys work, and letters such as Y and L no longer act as other keys.
- **Microsoft Office:** the setup no longer fails near its end when an administrator installs from the account of another user.
- **Sound for more Linux programs:** programs that need PulseAudio, such as OBS Studio, can play sound and record from the microphone. anyOS asks before each recording and shows the name of the program.
- **Changed files show the right time:** a file that a program overwrites without changing its size gets a new modification time. Before, it kept the old one, and build tools could take it for unchanged.
- **AVM, USB devices:** a running machine can have a USB device of the computer for itself, such as a drive or a serial adapter. anyOS asks first, and the device comes back when the machine ends. This was tested with Debian and made-up devices. Keyboards, sound devices, cameras and network adapters stay with anyOS.
- **AVM, 3D:** programs in a Linux machine can draw with Vulkan if *3D acceleration* is on. This was tested with Fedora 45.
- **Forger:** a bucket takes water from lakes and puts out fires, and water splashes in drops instead of cubes.
- **Forger:** a new world begins in the morning, saved worlds keep their time of day, and nothing attacks while the first letter of the campaign is open.
- **Forger:** the campaign "The last rail" can be played in eight chapters, with four different ends, forty-five new side tasks and a diary (key J). In the last chapter a Tokamak you build gives two growing towns their power. On the way to the north old charts lead into the wild, ten stakes mark two ways on a wide map, and the rails follow the one you choose. Two stations have to be built, and behind the last one the ruin of a plant lies in thick fog: its molten core makes ill, a protective suit helps, and diaries tell why the rails are gone. Then you decide about nuclear power: build a reactor, shut the old core in with concrete until the fog lifts, or do without. Slag that leaks from the plant has to be found with a radiation counter. After long rain the rivers rise: sandbags or stone have to shut off the houses at the bank, in one night the flood takes what nobody holds, and afterwards two villages grow into towns. Tap W twice and hold it to run, and the crosshair can be seen on bright ground too. A right click opens the workbench, the name of the chosen thing appears above the bar, and whoever lies down in a bed at night slowly falls asleep and wakes in the morning. Nobody gets stuck at the invisible edge of a slope any more.
- **Forger:** water ends in a round line on the beach, gets shallow and clear there, and no longer follows the edges of the blocks.
- **Forger:** it gets dark below ground. A pit or a tunnel loses the light of day with every block, and only lamps and fire light a mine.
- **Forger:** wolves have a trail and a den, a second engine waits to be dug out, a helper builds a branch line, and mail trains keep a timetable. Friends keep something for you, and a good name makes trading cheaper.
- **Forger:** wheat ripens in winter in a house of glass. Neither snow nor rain gets on things below a roof.
- **Forger:** electric high-speed trains. They need a wire over the track and a substation with power, reach 160 km/h and brake by themselves before curves.
- **Forger:** the key Q throws things away.
- **Visual Studio starts faster:** anyOS now has the libraries of .NET Framework programs compiled in the background after an installation, with the lowest priority. Before, Visual Studio compiled them anew at every start. In a test its second start took 10 seconds instead of 16. This also works for programs that are installed already.
- **anyOS Studio** keeps the beginning of the class and the function in view while you scroll. The expected and the actual value of a failed test open side by side. Tabs can be pinned, and a menu closes the others. Hints within the code name parameters and types. Behind a function stands how often it is used, a click lists the places. Your own code snippets are inserted by a short word, and Tab leads through the places to fill in. It marks the lines changed since the last commit and can take them back one by one, brings unsaved text back after a crash, formats on saving and puts imports in order. Programs can stop at a function by its name and go on at another line. The debugger for Node.js follows worker threads, and its tests show their coverage. The keys of every command can be changed. Any two commits can be compared. Branches can be opened in folders of their own (worktrees), and submodules are supported. Git signs in to servers and keeps the password in the keyring if you want that. A repository can be cloned right from the start page. Conflicts of a merge can be solved with both versions side by side. Branches can be merged, and single commits applied or reverted.
- **anySonar** fits the screen at 200 %. Pages that are taller than the window scroll, so no list is out of reach.
- **anyMail:** the settings keep their side bar while a page scrolls, and the dialogs for a new account stay in front of the main window.
- **Settings** opens one window. A second start shows its page there.
- **French and Italian:** the campaign of Forger, the descriptions in the App Store and the installation are translated.
- **Packages:** Escape closes the windows that install packages, also those of Windows, macOS and Android. A damaged file is called damaged, and more reasons are translated.
- **Sharp symbols:** the symbols on buttons, in lists and in setup windows are drawn for the size and scale of the display. Before, all came from pictures of 32 pixels, and larger ones were blurred.
- Forger: coal power stations. A boiler burns coal below a chimney you wall up yourself: the higher it is, the better it draws. With water and turbines one boiler gives up to 340 kW. Belts feed it, and goods wagons beside a belt tip their coal onto it.
- Forger: a lamp on a tower beside wide water is a lighthouse. Its beams go around at night and show the way home from far out.
- Forger: new side tasks about a coal power station, a deep seam, a lighthouse, fishing through the ice and a road over frozen lakes.
- Forger: railway tunnels have walled entrances with an arch of cut stones, and a brick vault inside. The hill ends cleanly at the wall, and the ballast climbs with the rails. Old worlds get this too.
- Forger: folds in the land and corners of rooms no longer have hard dark lines, the shadow there is soft and as deep as light really allows.
- Forger: in winter ice grows on rivers and lakes from the shore outwards. Thin ice cracks and breaks under you, icy water takes your health, and holes freeze over again. Cut a hole to fish through it. Ships break thin ice and are held fast by thick ice.
- Forger: new land appears without stutter, it is built in half the time.
- **Linux system folders:** only root creates new names in folders such as `/var` and `/run` of the Linux environment. Before, every account could prepare the folder of a service that is installed later.
- **Windows services** that an installation sets up no longer run as `root`. They have an account of their own that can change the folders and settings of Windows programs, but not anyOS itself. Files of older installations move to it at the next start; Windows programs wait for this and say so. Such a service can still reach signals and pipes of Windows programs that `root` runs, if these let administrators in.

## 0.5.6143 (2026-12-26)

**Please update if your computer uses an original Windows driver, for example for Wi-Fi.** anyOS could stop with "CPU exception" while it starts.

If anyOS stops while it starts, switch the computer off and on again. After two failed starts it leaves the Windows drivers out once, so that you can sign in and install this update. The drivers are back at the next start. If Wi-Fi is missing then, use a network cable or restart once.

- **Start with Windows drivers:** the turning ring below the logo no longer stops the computer when it moves on just while a Windows driver works. This happened by chance, on some starts only.
- **Restarting quickly:** two restarts within half a minute after the start no longer count as failed starts. Before, the next start could leave out the Windows drivers, and Wi-Fi was missing.
- **Forger:** at a research desk sixteen topics lead step by step to a nuclear reactor, which can also melt, and to a Tokamak that burns heavy water and gives light to many villages. Power lines now have real limits, so a line goes dark when its parts need more than its sources give, and villages can be supplied with electric light. All players of a network game need the same version. A campaign, "The last rail", has begun: its first four chapters can be played, with people to talk to and decisions that stay: villages are supplied by train, a ram lifts river water through pipes to their fountains, families move into houses you build, a storm announces itself, and five villages get electric light until somebody saws off a mast at night and has to be caught. A track wagon with a crane lays rails in front of the train while it drives. Storms now come up as a dark front from one side, hide the sun and raise waves that rock boats; distant mountains lie in shadow where the sun does not reach them; people in villages walk around each other instead of hopping and pushing. Ships that nobody is aboard of keep rocking on the waves with a dry deck. Rain and waves put out torches that have no roof; fire steel lights them again, and villagers look after their own.
- **Programs that use the same files at once** wait less for each other: when one is done, the next goes on immediately instead of up to a millisecond later.
- **Large Windows libraries load only what is needed:** the code of a large 64-bit library is read from the disk when the program gets to it, not all at once. That saves memory and time at the start of large programs.
- **Windows programs with many threads give memory back faster:** one notice to the other processors serves many small releases. One of them takes about a tenth of the time.
- **Windows programs wait without delay:** a program that waits for another thread, a lock or the end of a program goes on at once. Before, it looked every millisecond. In a test, signals between two threads became more than 30 times faster.
- **Linux and Android programs that wait** for data from another program or thread now sleep until it arrives. Before, they looked every millisecond. In a test, 16 waiting threads used about 85 times less processor time. Waiting for the network works as before.
- **Android system files** load page by page when an app reads them, no longer as a whole at the start of each app.
- **Windows programs that map a file** get an error when they read past its end, as in Windows. Before, they read zeros there.
- **Linux programs with several threads** that share the work of one event list no longer get an event a second time that another thread has already dealt with.
- **Linux and Android programs** can read the name of a thread also if it is shorter than 15 characters. Apps that show maps with MapLibre crashed because of this.
- **App Store:** the lists of Android apps are read again only when something changed, and not in the first ten minutes after signing in. Before, anyOS read about 256 MB after every sign-in, just when the first programs start.
- **Android apps** also start for a user who has not installed any app yet. Before, the services for Android apps could end with an error.
- **Android apps with Google Maps** show a map from OpenStreetMap with streets, names and pins. This needs no Google account. Satellite pictures and traffic are missing.
- **Installing and removing Android apps** needs less reading: only the catalog of the app's source is checked, and none to remove an app. Before, all catalogs were read each time.
- **Dock:** three different Android apps keep their own icons. Before, they could share one icon as if they were one app.
- **Names that do not exist** are answered at once instead of reading the whole folder again. Programs ask for many of them when they start.
- **Security:** reading and writing a whole drive past its files, and changing its partitions, now needs root. Setting the clock and the name of the computer needs an administrator.
- **Windows programs that talk through pipes** no longer wait for fixed pauses, and a new thread takes its stack only when it needs it.
- **Large Windows libraries** that are already in memory load about three times faster. A library of 60 MB takes 6 instead of 17 milliseconds in each program that uses it.
- **Starting programs while others write:** a program no longer waits for seconds until another one has finished writing a large file. In a test with two writers the usual wait fell from 7.6 seconds to 11 milliseconds.
- **Starting the same program again** no longer reads its file from the disk, and its running copies share memory.
- **Linux services:** a database server such as PostgreSQL goes on after the command that started it. LXE creates the users and folders that a package needs. Before anyOS switches off, it asks Linux programs to end and waits up to 10 seconds for them, for services up to 30.
- **Faster Linux windows:** programs with GTK 3 draw blended pictures several times faster. DBeaver no longer hangs while it connects.
- **Menus of Linux programs** open right below their titles and mark the row under the mouse, also in programs such as Eclipse where they did not. A window that is larger than the desktop gets a smaller size instead of a smaller, blurred picture. Eclipse creates, runs and debugs a Java project. The green button also makes a program smaller that starts in full size, such as Firefox.
- **Linux packages:** LXE checks the signature of Debian before it uses a package list, and the SHA-256 digest of every package. The first installation after the update loads the list once more, so it needs the internet.
- **Linux programs for several users:** after an administrator has installed Linux programs, other users can install some too, with the approval of an administrator. Before, this stopped with "failed to extract". What is installed belongs to the system, whoever installs it.
- **Linux programs in Terminal:** every user now has their own Linux home folder there too, `/home/lxe-` with the number of the user. Settings that users had in `/root` move there at the first start. Older files of root move to `/root/older-files`; root can copy its own settings back from there.
- **Writing in small pieces:** a program that overwrites a file in small pieces, such as a database, is several times faster. In a test with pieces of 16 and 32 KB the speed rose from about 120 to 550 MB/s.
- **Visual Studio:** Community 2026 builds a C# console program and runs it with Ctrl+F5. The program appears in a console window of its own. This was tested with a small project and without a signed-in account. .NET Framework 4.8 has to be installed first. Breakpoints, Windows Forms and C++ are not tested yet.
- **anyOS Studio** shows parameters while typing, who calls a function and which types are derived from another. While a program is stopped, values stand behind the lines. A program can stop as soon as a variable changes, or at every exception. The editor wraps long lines, keeps bookmarks, lists open tasks, follows `.editorconfig`, colours names by their meaning and shows a definition inside the text.
- **Font Viewer** opens font files again.
- **Security of Windows programs:** only an administrator changes the folder where WXE checks its downloads. `wxe install-powershell` therefore asks for one.

### Known issues

- PowerPoint's window sometimes stays dark at the start.
- Visual Studio takes long to start. Making Windows programs start faster is the main work for the next version.
- The issues listed for [0.5.5768](https://github.com/brianmayclone/anyos/releases/tag/v0.5.5768) still apply, except for sound and Secure Boot in AVM, PDF files in Word, hidden dialogs in Office, the slide in PowerPoint and the size of large files.

### How this was tested

All of this ran in virtual machines, with this version (commit 76abe328d):

- Kernel self-tests and the full regression passed without a failure, including the checks after a restart.
- A new installation from this ISO on an NVMe drive, followed by installing and opening Claude Code from the App Store.
- An update from 0.5.5874 with an original Windows network driver, then five hard resets and three quick restarts from the desktop. It started every time, with the driver running.
- An update from 0.5.5768 with Claude Code installed.
- Linux programs: four packages and GIMP as an ordinary user, several users one after the other, refused packages with a wrong signature, and an update with programs that an administrator had installed.

Not tested: this version on real hardware, and a power failure exactly while the Linux home folders are moved at the first start.

## 0.5.5874 (2026-12-26)

**Please update if you copy or move files above 4 GB in Finder.** In 0.5.5768, Finder could discard a finished copy of such a file.

- **Large files:** files above 4 GB show their real size everywhere, and Finder no longer discards a finished copy of them. Finder copies and moves in the background, shows the progress and can be stopped.
- **Large downloads:** the desktop no longer freezes while something downloads for a long time or many programs are busy. `wget` counts correctly beyond 4 GB and notices if such a download was cut off.
- **Security:** anyOS now checks the user before a program ends another one or changes its priority. Before, every user could end programs and services of others. Administrators still can. What a program started itself, also with `sudo`, it can still stop.
- **Signing out:** after a standard user has signed out, any other user can sign in, also an administrator. Before, this needed a restart. Every sign-in now starts its own desktop, and programs left behind lose access to the screen.
- **Linux apps:** a right click on the icon of a Linux app in the menu bar shows its menu. An app that keeps running after its window was closed, such as Claude, can be ended there.
- **Java:** `jstack` and `jcmd` can read the state of a running Java program.
- **Windows apps:** dialogs stay above the window they belong to. PowerPoint shows the slide, its text, notes and preview, but its window sometimes stays dark at the start. Word can write PDF files. All of this was tested with scripts and without a signed-in account.
- **AVM:** sound without gaps, drives that work in the background, and Secure Boot with a security chip (TPM 2.0) for guests. This was tested on AMD processors only.
- **Android apps:** an app no longer freezes when a surface closes while a picture arrives. Compressed textures load faster without a graphics card.
- **Quick search** opens at once, keeps what you type meanwhile and finds files and their content again. Every user has a private index.
- **anyOS Studio:** Git branches, who changed a line, back and forward, several text cursors, the same file side by side, and breakpoints that count or write a message.
- **Surf** draws more vector graphics correctly, and the first click into the address field selects the address.
- **Settings and language:** a new language applies to the menu bar, Dock and desktop at once. The light design is easier to read, and the first setup fits on low screens.
- **Terminal:** `program > file &` now writes the output to the file.
- **Forger:** storms break badly supported parts of buildings, rivers rise after heavy rain, and snow lies on roofs until it melts and slides off. Distant trees no longer fall through the picture: with a 3D graphics card the land up to 600 m away now consists of the same blocks and materials as nearby, also what players have built, and only gets coarser with the distance. Blocks can be drawn up to 500 m away there. All players of a network game need the same version.

### Known issues

- Font Viewer crashes when it opens a file, and some Windows programs made with WPF show empty windows. Both are already fixed for the next version.
- PowerPoint's window sometimes stays dark at the start.
- Starting a program can take several seconds while others write large files.
- The issues listed for 0.5.5768 below still apply, except for sound and Secure Boot in AVM, PDF files in Word, hidden dialogs in Office, the slide in PowerPoint and the size of large files.

### How this was tested

All tests ran in virtual machines on an AMD processor.

- This ISO was installed on an empty NVMe drive and on an empty SATA drive. Claude Code was installed from the App Store and started on the NVMe system.
- An installation of 0.5.5768 was updated with the signed files of this release. It restarted, and Claude Code still worked.
- Finder copied a file of 5 GB, and the copy was identical.
- The other changes were tested by their own runs during development. The full run with Linux and Windows programs was not repeated for this version.
- Not tested with this version: real computers.

## 0.5.5768 (2026-12-25)

LXE (Linux) and WXE (Windows) are beta. AXE (Android) and MXE (macOS) are alpha.

anyOS no longer supports CoreFS. A system that is installed on CoreFS has to be installed again; save your files with the old version first. Do not repair or write to a drive of an older anyOS installation under Windows or Linux before you have used it once with this version.

### New

- **Windows apps:** Word, Excel and PowerPoint from Microsoft 365 start on anyOS. A script created, saved and reopened documents, also with ordinary accounts. Outlook opens the setup of a mail account and Teams the sign-in page. Everything was tested without a signed-in account.
- **Windows setups and games:** the demo of Battlefield 2 can be installed from Finder and played against bots. In a virtual machine with a GeForce RTX 5090 it ran at 42 to 54 frames per second in Full HD. Steam can sign in, open the library and install games, but so far only with an extra OpenGL library that is not part of anyOS. No game from Steam was playable yet.
- **Mac apps:** the App Store installs, updates and removes 15 macOS programs. We completed a task with 20 programs, among them LibreOffice, GIMP, Firefox, VLC, Audacity and Cyberduck, many of them made for Apple silicon. Firefox needs at least 4 GB of memory, 8 GB is better.
- **Android apps** come from several free stores and stay up to date. They can draw through the graphics driver, and microG is included in a first version without accounts and push messages.
- **3D for Linux apps:** programs with Vulkan 1.3 draw through anyOS without any setting. Without a supported graphics card the processor does the work, which is slow for games.
- **Linux apps:** windows can be resized and maximized. A note tells you if a program keeps running after its window was closed.
- **anyOS Studio:** C#, Java with Gradle, Go and Python with templates, suggestions, tests and a debugger. It can also develop drivers and the kernel of anyOS, and build and test Android apps in Java. Google's tools for that are only downloaded after you accept their license.
- **Forger**, a building game with physics: rivers drive water wheels, conveyor belts and lifts carry things and people, villagers trade, and helpers learn by watching. Ships sail with a wind that turns and gusts. A short introduction shows new players how to play. It can be played in a network if all players have the same version. Without 3D graphics it is slower.
- **AVM**, the virtual machines of anyOS, can start with UEFI and use up to 32 GB of memory. Windows Server 2022 can be installed and used with network, sound and mouse. Debian, Alpine and FreeDOS were tested too.
- **Discs and ISO files:** discs appear when you put them in, Eject opens the tray, and a double click opens an ISO file. DVDs and Windows media with UDF can be read too.
- **Surf:** downloads ask where to save and show their progress, words without an address start a search, background tabs give memory back.
- **Image Viewer and Video Player** have a new toolbar and clear messages. The App Store shows the original icons of the programs.
- **USB drives and memory cards with FAT** appear in Finder, read-only for now.
- **AMD graphics, for testing:** a driver for Radeon cards and Ryzen graphics since 2016. It has only been checked on a simulated card and runs only if you choose **AMD 3D driver test** in the start menu. If the screen stays black for more than a minute, hold the power button and start normally.

### Faster

anyOS uses these features where the processor or adapter has them, and works as before where it does not:

- **Encrypted connections** use the AES, SHA and AVX2 instructions.
- **NVMe drives** use several queues.
- **Memory** comes in 2 MB pages where that fits.
- **Processors** share work between whole cores first and rest longer when idle. Programs can use AVX-512.
- **Network:** selective acknowledgements, and large segments on supported adapters. The web and FTP servers send files in larger pieces.

### Fixed

- **Data loss:** when several threads or programs changed the same file at once, writes could get lost or end up in the wrong place. This also affects 0.4.4850, so please update. A file that is deleted while a program still writes to it no longer damages others.
- **Data loss:** a folder disappeared when only the case of its name was changed. This also affects 0.4.4850.
- **Data loss:** files on network folders (SMB) could be written into the wrong file. This also affects 0.4.4850: do not write to network folders with older versions, and compare files you copied there with the originals. Overwriting, renaming and creating folders work now, and a full or unreachable server is reported.
- Large Linux programs no longer freeze when they start another program.
- What a Linux program changed in a mapped file is kept, even if the program is ended by force.
- Switching off from the sign-in screen works after a change of the resolution.
- Pictures and icons are sharp at 125, 150 and 175 percent.
- Bluetooth drivers from an update are kept, and prepared drivers can be updated and removed.
- App starts are no longer lost while another app asks for permissions.
- A program that crashes while it writes no longer blocks the file system or the restart, also on a busy disk.
- USB drives with FAT that are plugged in at startup appear in Finder.
- `fsck.exfat` checks large drives within seconds. It does not repair them.
- Setups in MSI packages start much faster when large programs are installed.
- Word centers lines with a euro sign correctly.
- Many short programs in quick succession no longer use up the memory.
- Python programs for Linux can use encrypted connections, so pip installs packages.
- The installer lists every destination once and in plain words.
- Search finds apps by their English and German names, and desktop shortcuts of Windows programs work.
- Status messages use symbols and plain text instead of colored text.

### Security

- **Certificates of servers are now checked.** Earlier versions, including 0.4.4850, encrypted connections but accepted any certificate, so somebody in the same network could have pretended to be a server. This affected Surf, anyMail, the App Store and other anyOS programs. Updates of anyOS itself were protected by their own signature. Please update.
- If something is wrong with a certificate, a dialog explains it and you decide. **Settings → Certificates** lists the servers you trust. Trusted authorities come from Mozilla's list, which is part of the system and updates itself.
- Certificates that their authority has revoked are refused. If a server leaves out part of its chain, anyOS gets the missing part itself. You can add the authority of your company in Settings.
- Only the program that asked can read an answer of the keyring.
- Protection against Spectre attacks between users and sandboxes, and UMIP.
- Intel processors before 2019 are not yet protected against Meltdown and MDS.

### Known issues

- PowerPoint does not show the slide and its preview yet. Word cannot create PDF files, and Excel is slow when a program fills many single cells.
- In Office, a dialog can slip behind the main window when you click that window, and the program then seems frozen.
- Automatic saving in Word and Excel is untested. Save your documents yourself.
- AVM has no 3D graphics for guests, no Secure Boot and no TPM, so Windows 11 cannot be installed. Sound has short gaps. It has only been tested on AMD processors.
- Visual Studio 2026 is not usable yet. Its installer copies all packages, but we have not seen it finish.
- Surf cannot continue an interrupted download or print. Google Search, Deutsche Bahn and Stack Overflow turn it away.
- Linux support downloads its base from the internet before the first Linux app is installed.
- Finder shows files larger than 4 GB with a size of 4 GB. Their content is complete.
- The first start of an Android app after booting can take a minute on a slow or busy drive. Android 3D graphics have only been tested on a virtual graphics card.
- The Android emulator in Android Studio needs 16 GB of memory.
- Mac apps do not show Chinese, Japanese and Korean characters yet, windows with web content stay empty, and programs made with Swift do not start. DaVinci Resolve does not run.
- YouTube plays with picture and sound, but without signing in playback stopped after a little less than a minute in our tests.
- On some notebooks the graphics processor is not accelerated yet.
- Windows drivers, such as those for Intel Wi-Fi, are not part of this download. With a wired connection, Settings → Update finds them, or use Install-Preparation.

### How this was tested

All tests ran in virtual machines on an AMD processor.

- The kernel tests passed. A full run with Linux and Windows programs, repeated after a restart, passed on version 0.5.5767. The only change since then is the introduction in Forger.
- This ISO was installed on an empty NVMe drive and on an empty SATA drive. Claude Code was then installed from the App Store and started, and Surf opened GitHub.
- An installation of 0.4.4850 was updated with the signed files of this release. It restarted, and Claude Code still worked.
- Version 0.5.5767 also builds from a fresh copy of the source on an empty Ubuntu 26.04.
- Not tested with this version: real computers. The areas above were tested by their own runs during development, some of them on slightly older versions.

## Between 0.4.38 and 0.5

See the [releases page](https://github.com/brianmayclone/anyos/releases) for these versions.

## v0.4.38 — 2026-03-13

### Bug Fixes

#### Ventoy Black Screen Fix (VBE Framebuffer Offset)
- **Root cause**: bochs-drm (Linux DRM driver) allocates framebuffers at arbitrary offsets within VRAM via GEM/VRAM helpers, then sets VBE registers `X_OFFSET` (reg 8) and `Y_OFFSET` (reg 9) to point the display start to that offset. CoreVM was always reading from VRAM base address `0xE0000000`, missing the actual framebuffer at e.g. offset `0x300000`.
- **New FFI**: `corevm_vga_get_fb_offset()` — reads VBE offset registers and calculates the byte offset into VRAM where the active framebuffer starts
- **vmmanager + vmctl**: Both updated to read from `0xE0000000 + vbe_offset` instead of `0xE0000000`
- **Result**: Ventoy 1.1.10 GUI now renders correctly at 1024×768×32

#### BAR2 MMIO Layout Fix (QEMU bochs-display Compatibility)
- **SvgaDispiMmioProxy**: Corrected QEMU BAR2 MMIO layout — VBE DISPI registers live at offset `0x500` within BAR2 (not at offset 0), VGA I/O ports at offset `0x000`
- Fixes VBE register reads/writes from Linux bochs-drm driver running inside guest

### Features

#### CoreVM Device Improvements
- **CMOS/RTC**: Full date/time registers (seconds through year), status register A/B/C with periodic interrupt support, NMI masking, 13 standard CMOS RAM fields
- **fw_cfg DMA**: Complete DMA read transport (`FW_CFG_DMA_CTL_READ`), `etc/e820` table generation from memory map, `etc/acpi/tables` and `etc/acpi/rsdp` ACPI table serving
- **AHCI**: COMRESET/COMINIT handshake (SStatus transitions), PxIS register accumulation, proper PxCI bit clearing after command completion
- **PS/2 Controller**: Output buffer status tracking, sequential scan code delivery, proper status register bit management
- **SVGA**: Text mode detection from VBE register writes (BPP=0 or enable-bit cleared), improved mode change logging

#### vmctl CLI Enhancements
- Enhanced framebuffer diagnostics with VBE offset display
- Improved screenshot capture using correct VRAM offset
- Better graphics mode detection and status reporting

#### KVM Backend
- Duplicate memory region detection and removal before re-registration
- SIGALRM-based timer for periodic KVM_RUN exit handling
- Improved vCPU cancel/exit tracking

### Statistics
- **15 files changed**, ~880 lines added, ~264 lines removed
- **5 commits** since v0.4.37

---

## v0.4.0 — 2026-03-11

### Features

#### Fullscreen Mode Support
- **Alt+Enter toggle**: Windows registered as fullscreen-capable can enter/exit fullscreen via Alt+Enter
- **Ctrl+Alt+Del escape**: System-wide hotkey to force-exit fullscreen mode
- **Compositor integration**: Full-screen window hides menubar, background, and other windows; `damage_all()` ensures correct redraw on exit
- **Automatic SHM resize**: anyui automatically resizes window SHM buffer to screen dimensions on enter and restores original size on exit — no per-app resize code needed
- **Direct framebuffer access** (kernel syscalls `sys_grant_framebuffer` / `sys_revoke_framebuffer`): Maps GPU framebuffer at VA 0x19000000 into fullscreen app for zero-copy rendering
- **LibGL fullscreen rendering**: `gl_init_fullscreen()` / `gl_swap_buffers_fullscreen()` copy rendered frames directly to the mapped framebuffer, bypassing SHM compositing
- **IPC protocol**: New commands CMD_SET_FULLSCREEN_CAP (0x1030), CMD_REQUEST_FULLSCREEN (0x1031), CMD_EXIT_FULLSCREEN (0x1032) with corresponding responses and events
- **GLDemo**: First fullscreen-capable app — Phong-shaded 3D scene renders at native screen resolution in fullscreen

#### Stack: Kernel -> Compositor -> libcompositor -> libanyui -> App
- Kernel: `sys_grant_framebuffer` / `sys_revoke_framebuffer` syscalls (259/261), `unmap_page_in_pd` for foreign address space unmapping
- Compositor: `enter_fullscreen()` / `exit_fullscreen()` with layer visibility management, `FullscreenCapability` per window
- libcompositor: 3 new DLL exports (set_fullscreen_capable, request_fullscreen, exit_fullscreen)
- libanyui: Fullscreen events (EVENT_FULLSCREEN_ENTER/EXIT), automatic window resize on transitions
- libanyui_client: `Window::set_fullscreen_capable()`, `on_fullscreen_enter()`, `on_fullscreen_exit()`, `get_fullscreen_info()`
- libgl: `gl_init_fullscreen()`, `gl_exit_fullscreen()`, `gl_swap_buffers_fullscreen()` with FXAA support

### Statistics
- **26 files changed**, ~1,087 lines added
- Full-stack feature spanning kernel, compositor, 6 libraries, and 1 app

---

## v0.3.164 — 2026-03-11

### Performance

#### libgl Rasterizer — Heap Allocation Fix
- Eliminated per-frame heap allocations in `draw()` and `draw_elements()` that caused gradual FPS degradation (60 FPS → 4 FPS over time)
- Replaced `Vec` clones with raw pointers, stack-allocated arrays, and reusable static buffers
- Prevents heap fragmentation in long-running 3D applications

#### CoreVM Optimizations
- Enhanced control flow and memory management in the x86 virtual machine engine

### Features

#### ARM64 Architecture (v0.3.164)
- Improved exception handling with better fault diagnostics
- Enhanced SMP initialization sequence
- Improved syscall management for AArch64

#### ACPI & Interrupt Routing
- Implemented DSDT with `_SB.PCI0._PRT` for proper PCI interrupt routing
- Direct GSI (Global System Interrupt) routing for PCI devices
- Enhanced IOAPIC and LAPIC debugging output
- LAPIC LINT0/LINT1 properly unmasked for PIC interrupt acceptance
- Improved IRQ vector mapping with better LAPIC priority handling
- Refactored LAPIC timer handling with proper IRQ fallback logic

#### CoreVM x86 Emulation
- Added `RDFSBASE`, `RDGSBASE`, `WRFSBASE`, `WRGSBASE` instruction support (FSGSBASE)

#### Clock App
- Migrated to modern anyui framework
- Added countdown timer with desktop notifications

#### Physics Engine (libgl)
- Added `linear_damping` property for rigid bodies

#### Settings App
- Added toggle for serial verbose output

### Bug Fixes
- Fixed PIC delivery logic with proper fallback to LAPIC
- Improved terminal rendering and input handling
- Fixed compositor window input handling edge case

### Statistics
- **50 files changed**, ~3,100 lines added, ~1,000 lines removed
- **18 commits** since v0.3.161

---

## v0.3.161 — 2026-03-09

### Major Features

#### Terminal Emulator Rewrite
- Complete rewrite from legacy UI to the modern **libanyui** framework
- **7 color themes**: Default, Dracula, Solarized Dark/Light, Monokai, Nord, Gruvbox, One Dark
- **Unicode support**: CJK wide characters (2-column rendering), combining/diacritical characters
- **Hyperlinks**: OSC 8 protocol with Ctrl+Click to open
- **5000 line scrollback** (up from 500) with visual scrollbar and regex search
- Full **ANSI escape sequence** support: 256-color, true-color, bold, italic, underline, strikethrough, blink, reverse video
- **Alternate screen buffer** for vi/nano/htop
- **Mouse tracking** (modes 1000, 1002, 1003, 1006 SGR)
- **Bracketed paste mode**
- **Shell features**: Job control (bg/fg/jobs/Ctrl+Z), logical operators (&&, ||, ;), pipes, redirection (>, >>, 2>, <), variable expansion ($VAR), command substitution ($(cmd)), here-documents (<< EOF)

#### Physics Engine (libgl)
- New **rigid body dynamics engine** integrated into libgl.so
- Collider types: sphere, infinite plane, axis-aligned box
- Configurable gravity, mass, restitution (bounciness)
- Semi-implicit Euler integration for stable time-stepping
- Per-body forces, impulses, and angular velocity
- **20 new C FFI exports** (libgl total: 105 exports)

#### Signal Handling & Job Control
- Enhanced `kill()` syscall: now accepts signal parameter (SIGKILL, SIGTSTP, SIGCONT, etc.)
- **13 signal numbers** documented and implemented (SIGHUP through SIGTTOU)
- New `ThreadState::Stopped` for proper job control
- `try_waitpid()` returns STOPPED status (0xFFFFFFFD)
- SIGCONT properly clears pending stop signals
- New `send_signal()` helper in anyos_std

#### Window Management
- **Edge snapping**: Drag windows to screen edges for half-screen tiling
- **Window tiling**: Auto-arrange all windows in a grid layout
- Improved modal dialog z-ordering above popup menus

### New Applications

- **Notifications** — Desktop notification history viewer with DataGrid UI and JSON persistence
- **Forger** — 3D voxel world with Minecraft-style block terrain (uses libgl physics + software rasterizer)

### Improvements

#### FTP Client (`ftp`)
- 5 new local commands: `lpwd`, `lcd`, `lls`, `lmkdir`, `lrm`
- Tab completion for remote files
- Improved help with separated remote/local command sections

#### `ls` Command
- `--color` flag for colorized output (blue=directories, cyan=symlinks, green=executables)

#### libanyui
- **Tooltip system** with 500ms hover delay
- `anyui_canvas_draw_text()` for text rendering on Canvas widgets
- Font rendering to raw pixel buffers

#### Kernel
- New `SYS_SET_SERIAL_VERBOSE` syscall (283) for runtime serial debug output control
- `serial_verbose_println!()` / `serial_verbose_print!()` macros for conditional driver logging
- Improved signal delivery and scheduler re-entry after SIGCONT

#### Forger (3D Demo)
- Half-resolution rendering for performance (4x pixel reduction)
- Reduced view distance and chunk generation for software rasterizer stability
- Backface culling enabled

#### GL Demo
- Physics integration demo with bouncing spheres
- Skybox and improved scene rendering

### Bug Fixes
- `glUniform1f()` now correctly broadcasts value to all 4 components
- Fixed window drag accidental snapping (only snaps when mouse actually moved)
- Fixed modal dialog z-order above popup menus
- Improved VNC keyboard input handling

### Statistics
- **184 syscalls** (was 183)
- **105 libgl exports** (was 85)
- **29 GUI applications** (was 27)
- **152 files changed**, ~9,700 lines added, ~2,700 lines removed

---

## Previous Releases

See git log for earlier release history.
