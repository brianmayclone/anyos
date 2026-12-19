# Surf live site checks

Use a private overlay of the [shared UEFI guest](../../docs/compat-vms.md)
with the Surf and libanyui builds under test. Record the manifest commit,
build revision, locale, viewport and whether the profile is fresh. Use one
ordinary signed-out guest with working DNS and TLS. For comparable small
window checks leave the display at 1024 × 768 and open Surf from Terminal.

```sh
/Applications/Surf.app https://www.google.com
```

Open each remaining address through the address bar. Wait for the page to
settle and record evidence after 5, 20 and 60 seconds when it stalls. Type
`rust` in the page search field and press Enter once. Record the resulting
hostname, query and selected result. Keep screenshots and detailed guest
logs private. Decline optional cookies when prompted. Avoid authentication
and paid content.

| Site | First page | Search | Navigation | Images |
| --- | --- | --- | --- | --- |
| www.google.com | Scroll the privacy dialog, decline, check that the search field is accessible | Verify the query appears once and results come from Google | Open an organic result, go Back, then follow a home page link | Check the logo and actual thumbnails under Images |
| www.microsoft.com | Check that the home hero, product navigation and search button load | Expand search, submit and verify Microsoft results | Open a product, go Back, then open Windows | Check the logo, hero and a product image after scrolling |
| www.youtube.com | Wait for the real header and editable search field | Check the results URL, visible titles and durations | Open a public thumbnail and return to results | Confirm at least two distinct thumbnails replace the placeholders |
| www.bing.com | Check the homepage photograph and editable search field | Verify Bing results for the single query | Open a result and use Back to restore the results | Follow Images and check that actual previews appear |

When a Google challenge or rate limit appears, verify that the displayed
hostname and the Network panel still show a Google navigation. Check that
no request to a second search engine carries the query before the user
explicitly selects a different destination.

For YouTube, use a public clip with motion and sound. Record its title.
Start playback, check that the time advances and compare two moving frames
at least five seconds apart. Verify audible, synchronized output through
the guest audio device. Pause, resume, seek and return to the results.
A black player, poster or time label alone cannot establish playback.

Mark each step passed, failed, blocked or untested. Keep server refusals,
challenge pages and alternate search providers separate from first-party
results. A successful HTTP status alone cannot establish usability.
Repeat each failing action in a fresh session and compare it with a local
fixture where possible. Retain the four site results separately because
the network, page variant and prior consent state can all vary.
