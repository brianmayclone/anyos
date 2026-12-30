# Surf identification on 15 public home pages

On 30 December 2026 both identifiers gave the same HTTP status, title sample
and redirect host on all 15 initial responses. No site in this sample showed
a disadvantage for the proposed identifier on the first request.

| Status with both identifiers | Sites |
|---|---|
| 200 | www.bing.com, www.reddit.com, www.wikipedia.org, www.twitch.tv, www.nytimes.com, brave.com, duckduckgo.com, www.apple.com |
| 302 | www.yahoo.com, www.netflix.com, www.microsoft.com, www.canva.com, github.com |
| 202 | www.amazon.com |
| 403 | www.ebay.com |

Yahoo pointed to de.yahoo.com. The other four redirects stayed on their
original hosts. Amazon returned an untitled response and eBay an error page.
Even a 200 response may require scripts before it shows useful content.

## Method and limits

The host test paired one anonymous HTTPS GET of `/` per identifier on each
host, alternating which identifier went first. It used Python's HTTP client
with Surf's document request headers and German language preference. The only
header varied within each pair was User-Agent.

* Current on 00d6bf4205f5 — `Mozilla/5.0 (anyOS; x86_64) Surf/0.1`
* Proposed — `Mozilla/5.0 (anyOS; x86_64; rv:0.6) Surf/0.6`

The comparison used up to 65 characters of the decoded title and checked for
a challenge header and common waiting titles. Some body sizes varied.
No redirects were followed, cookies saved, scripts run or subresources
requested. This measures the first HTTP response with the host TLS stack.
It does not establish full page rendering, sign-in or service availability
in anyOS. The test excluded Google services.

See the [static rendering and timing measurements](top50.md#large-css-themes-on-30-december-2026)
for a separate capture with different request headers.

## Native Surf comparison on 30 December 2026

A diagnostic build of Surf 0.6.9202 from 73b8207dec13 ran on the clean
x86-64 guest a71286e53c96. Each page opened in a fresh Surf process with
an empty cookie jar. A numeric launch argument selected the site and one
of the two HTTP identifiers above. The first identifier alternated by site.
All 36 request headers matched the intended variant. Every pair had the
same HTTP status sequence.

The test used Surf's native HTTPS client and renderer. It allowed only the
main document and selected public HTTPS redirects. Scripts and network
requests for subresources were disabled. This isolates the server's response
to the header. It leaves out script-based browser detection, external styles
and much of the content on dynamic sites. The shipped identifier is unchanged.

The table describes the first 880 × 520 RGB crop at (70, 130) on a
1024 × 768 desktop, about two seconds after Surf reported an interactive
document or the test stopped a redirect. Eleven pairs matched pixel for
pixel, including both locally stopped pairs.

| Site | HTTP with both headers | Visible result |
|---|---|---|
| Bing | 200 | Same search field and navigation |
| Reddit | 200 | Same logo on a largely empty page |
| Wikipedia | 200 | Same language chooser with missing glyphs tracked in #2822 |
| Amazon | 202 | Both crops blank |
| Yahoo | 302 | Test stopped both redirects before fetching the destination |
| Netflix | 302 → 200 at `/de/` | Same German offer and email field |
| Twitch | 200 | Only the spinner differed |
| Microsoft | 302 → 200 at `/de-de` | Current blank, proposed showed German product text |
| Canva | 302 → 200 at `/de_de/` | Both asked for a browser update |
| New York Times | 200 | Current showed the masthead and links, proposed blank |
| GitHub | 302 | Test stopped both redirects before fetching the destination |
| Brave | 200 | Same headings and crowded links |
| DuckDuckGo | 200 | Same logo and search field |
| eBay | 403 | Same error page with different reference numbers |
| Apple | 200 | Same vertical navigation list |

### Reverse-order check

A second build from the same revision and guest base allowed two additional
locale redirects. It reversed the order within each of four pairs and took
another capture four seconds after the first. All 14 request headers matched
the intended identifier.

* Microsoft and the New York Times showed their respective product text and
  masthead with both identifiers. Both pairs matched at both capture times.
  The first run's blank crops did not recur.
* GitHub redirected to `github.com/?locale=de-de` and returned 200 twice.
  The navigation menu matched at both times.
* Yahoo redirected to `de.yahoo.com/?p=us` and returned 200 twice. The
  current identifier's crop stayed blank while the proposed one showed the
  Yahoo logo and search field. Only one pair reached this destination, so
  the cause remains open.

Across the 15 sites there was no reproducible disadvantage for the proposed
header in this main-document test. Thirteen sites reached HTTP 200 with both
headers, including five via redirect. This count includes Canva's browser
warning. Amazon, eBay and the intermittently blank views limit what can
be concluded about usability.
