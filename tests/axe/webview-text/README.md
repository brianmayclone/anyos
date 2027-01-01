# Text of an app in a web view (#2901)

Descriptions, notes and licenses that an app brings itself are shown without
scripts and without a network, by `system/webview`. See
[Text.java](../../../bin/axe/runtime/java/org/anyos/axe/web/Text.java) for
what counts as such a text and
[texts.rs](../../../bin/axe/src/session/texts.rs) for the start of the service.

Install the APK with `axe install-local` as a normal user and wait for
`WEBTEXT_DONE PASS` and, from a second process of the app,
`WEBTEXT_SECOND PASS`. Before this change every view showed the notice of
[webview-missing](../webview-missing).

For `loadUrl`, the test replaces a green page with a blue HTML data URL.
Check for `WEBTEXT_OK local data URL`. The app sees the original address
including the fragment in both `getUrl()` and `onPageFinished`. The renderer
receives only the decoded document. Host cases in `webview-host/Texts.java`
also exercise Base64, unsupported media types and the size limits.
