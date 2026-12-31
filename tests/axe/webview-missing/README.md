# Android apps without a web view (#2901)

AXE has no full web view for apps yet. A stand-in in
[Missing.java](../../../bin/axe/runtime/java/org/anyos/axe/web/Missing.java)
keeps an app open that creates one: the app is told that the page failed
and the view says so.

Install the APK with `axe install-local` in a guest, with or without
`ANYOS_WEB_VIEW`, and wait for `NOWEB_DONE PASS`. The text of the app and
the notice below it have to be in the window, which must close with
`AXE_WINDOW_CLOSED 0`. Before the stand-in the app ended with
`UnsupportedOperationException` from `WebViewFactory.getProvider`.
