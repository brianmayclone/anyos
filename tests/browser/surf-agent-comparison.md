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
