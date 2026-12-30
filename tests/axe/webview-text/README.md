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
