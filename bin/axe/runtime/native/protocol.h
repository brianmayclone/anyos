// Stream between an Android app process and its desktop window.
// The app writes messages to AXE_OUT_FD and reads events from AXE_IN_FD.
#pragma once
#include <stdint.h>

struct axe_message { uint32_t type, length; };  // Followed by length bytes.
enum {
  AXE_FRAME = 1,  // axe_frame: the changed part of the current buffer.
  AXE_TITLE = 2, AXE_TOAST = 3, AXE_OPEN_URL = 4, AXE_CLIPBOARD = 5, AXE_IME = 6,
  AXE_READY = 7, AXE_FAILED = 8, AXE_ICON = 9, AXE_ORIENTATION = 10,
  AXE_BUFFER = 11,  // width, height; comes with a descriptor of BGRA memory.
  AXE_PICK = 12,    // axe_pick, then extensions separated by commas, 0x1f and a name.
  // Three lines with extensions, or an asterisk: files the app opens, a single one
  // and several it takes when they are shared. For the installer and after changes.
  AXE_OPENS = 13,
  AXE_FOLDER = 15,  // axe_folder, then a path below the folder, 0x1f and an argument.
  AXE_RECORD = 16,  // "1": the app records from now on, "0": no longer. The user is asked first.
  // "ask": may the app know the wireless networks around? The desktop asks the user.
  // "scan": look for them.
  AXE_NEARBY = 17,
  AXE_NOTIFY = 18,  // number of a notification (4 bytes), then its text.
  AXE_SHARED = 19,  // "text": it is in the clipboard, "failed": a file could not be passed on.
  AXE_CAMERA = 20,  // "1": the app wants pictures of the camera, "0": no longer. The user is asked first.
  AXE_WAKE = 21,    // only from the services that all apps share: a message waits for this closed app.
  AXE_OWN_FILES = 23,  // comes with a connection for the files of one process, see shared.cpp.
  AXE_WEB_TEXT = 24,  // the app has a text to show and waits for the service that draws it.
  AXE_RESTART = 14, // only from a further process of the app to the first: start again.
};
struct axe_frame { uint32_t surface_width, surface_height, x, y, width, height; };

struct axe_pick { uint32_t request, flags; };  // flags: 1 save a file, 2 several files, 4 a folder.
// Answered by AXE_ANSWER. What each operation does is in src/folders.rs.
struct axe_folder { uint32_t request, operation, folder; };

struct axe_event { int32_t type, a, b, c, d, reserved[3]; };
enum {
  AXE_POINTER = 1,  // a: 0 press, 1 release, 2 move. b, c: position.
  AXE_KEY = 2,      // a: action, b: Android key code, c: meta state, d: repeat.
  AXE_RESIZE = 3,   // a: width, b: height.
  AXE_CLOSE = 4, AXE_FOCUS = 5,
  AXE_SCROLL = 6,   // a, b: position, c: notches.
  AXE_BACK = 7,
  AXE_TEXT = 8,     // a: Unicode code point.
  AXE_CLIP = 9,     // a: length of the UTF-8 text that follows the event.
  AXE_NETWORK = 10, // a: address of the name server, 0 without a network.
  // A file the user picked: a: length of the name that follows, b: request.
  // Comes with its descriptor. Without a name the choice is complete.
  // Request 0 are documents from the desktop. AXE_OPEN=1 (open) or share in the
  // environment announces those an app starts with, AXE_FILES later ones.
  // The value after the request says whether the app may change the file.
  // The name is the number of the file, 0x1f and its name. A folder has no descriptor.
  AXE_FILE = 11,
  // a: length of the text that follows, b: request, c: 1 if it was carried out.
  AXE_ANSWER = 12,
  // a: length of the sound from the microphone that follows, 48 kHz stereo in
  // 16 bits. 0: this recording gets no more, the user refused or ended it.
  AXE_SOUND = 13,
  // a: length of what follows, b: 0 there is no adapter, 1 refused, 2 allowed,
  // 3 the result of a search: 48 bytes for each network with its address (6),
  // name (32), length of the name, channel, dBm, security as in libs/libwifi
  // and whether the computer is connected to it.
  AXE_NEARBY_NEWS = 14,
  // a: length of the picture that follows, b: 1 JPEG, 2 YUY2, c, d: its size.
  // Without a picture b is 0 and there are no more. c: 0 the user refused,
  // 1 the user or the device ended it, 2 there is no free camera.
  AXE_PICTURE = 15,
  // Files for request 0 follow. a: 1 to open one, 2 to share them with the app.
  AXE_FILES = 16,
  // Only to the services that all apps share: a: whether the user allows messages.
  AXE_MESSAGES = 17,
  // a: number of a notification that the user clicked on. AXE_NOTICE in the
  // environment names the one an app starts with.
  AXE_CLICKED = 18,
  AXE_FRAME_DONE = 100,
  AXE_SHOW = 101,   // only from the first process of the app to another: draw everything again.
};
