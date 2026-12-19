# AXE Android userspace notices

This image includes selected x86-64 open-source components of Android 14.
Android is a trademark of Google LLC. anyOS is an independent project.

The Android Open Source Project licenses most framework code under
[Apache License 2.0](https://source.android.com/docs/setup/about/licenses).
Individual components retain their own licenses. The SDK license
[section 3.5](https://developer.android.com/studio) refers distribution
of open-source components to the respective open-source licenses.

* NOTICE.txt and NOTICE.xml.gz are the upstream Android system image
  notices, including notices for components outside the installed subset.
* The individual compressed HTML notices cover the Android Runtime, Bionic,
  ICU, Conscrypt, timezone data and the Android framework client modules.
* sources.tsv identifies the input archives and source header. The
  OpenJDK and D8 entries describe build tools used on the host. Those
  tools are absent from this image.
* ../SHA256SUMS inventories installed runtime files and notices.

The Android 14 API 34 revision 4 AOSP system archive provides the platform
libraries, generated AIDL interfaces, framework resources, Java class
libraries, client JARs, fonts and data. Source trees include
[frameworks/base](https://android.googlesource.com/platform/frameworks/base/),
[frameworks/av](https://android.googlesource.com/platform/frameworks/av/),
[hardware/interfaces](https://android.googlesource.com/platform/hardware/interfaces/),
[ART](https://android.googlesource.com/platform/art/) and
[libcore](https://android.googlesource.com/platform/libcore/).
The Android 14 AOSP runtime APEX provides Bionic and linker64.
The font configuration has been reduced for AXE. AXE generates its own
linker configuration and runtime executable. No emulator, vendor image,
Google Play services, third-party application or application data is
part of this runtime.
