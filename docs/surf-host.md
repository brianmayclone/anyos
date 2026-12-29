# surf-host

> Moved from `CLAUDE.md` on 2026-12-29 without changes to the text below. Parts may be out of date, check the source before relying on them.

## surf-host — Standalone Linux Rendering (tools/surf-host/)

Standalone Linux-Build der Surf Rendering-Engine. Nutzt die gleiche HTML/CSS/JS-Pipeline wie anyOS Surf, kompiliert fuer den Host via `host` Feature-Flags.

### Build & Aufruf

```bash
cd tools/surf-host
./build.sh                                         # Nur bauen
./build.sh run https://www.wikipedia.de             # Fenster oeffnen
./build.sh run https://www.wikipedia.de 1280x960    # Mit Viewport-Groesse
./build.sh screenshot https://example.com           # Headless Screenshot
./build.sh screenshot https://example.com out.png full 1280x960 3000
./build.sh screenshot https://example.com 400-900 crop.png
```

Muss mit `cargo +stable` gebaut werden (nicht nightly). Die `.cargo/config.toml` im surf-host Verzeichnis ueberschreibt das anyOS-Target.

### Host Feature-Flags

Betroffene Crates: `anyos_std`, `libheap`, `dynlink`, `libfont`, `libfont_client`, `libanyui_client`, `libjs`, `libwebview`. Jedes hat ein `host` Feature das `#![no_std]` → `std` umschaltet und OS-spezifische Teile durch Linux-Aequivalente ersetzt.

**Wichtig bei Aenderungen an diesen Crates**: Sicherstellen dass sowohl `ninja` (anyOS-Build) als auch `cargo +stable build --release` in `tools/surf-host/` funktionieren.

### Architektur-Entscheidungen

- `libanyui_client/src/lib.rs` nutzt `include!("anyos_rest.rs")` um den anyOS-Code einzubinden, da Rust kein Block-Level `#[cfg]` fuer 1200 Zeilen erlaubt
- `libfont_client` im Host-Modus nutzt `extern "C"` Deklarationen (nicht `dep:libfont`), weil libfont ein eigenes `[workspace]` hat und als Cargo-Dependency den anyOS-Workspace-Resolver bricht
- `libfont` hat `crate-type = ["staticlib", "lib"]` — beide noetig (staticlib fuer anyOS-Linking, lib fuer surf-host)
- `tools/surf-host` ist in `Cargo.toml` (Root) unter `exclude` eingetragen um Workspace-Konflikte zu vermeiden

### Rendering-Aenderungen testen (ohne anyOS zu starten)

Nach Aenderungen an `libwebview`, `libs/libfont`, `libs/libjs` oder der CSS/Layout-Pipeline kann das Rendering direkt auf dem Host getestet werden, ohne anyOS booten zu muessen.

**Workflow:**

1. **Referenz-Screenshot erstellen** — Der User erstellt mit Firefox oder Chrome einen Screenshot der Zielseite als Vergleichsbasis (z.B. `referenz.png`).

2. **surf-host bauen und Screenshot erstellen:**
   ```bash
   cd tools/surf-host
   ./build.sh screenshot https://www.example.com ergebnis.png 1280x960
   ```

3. **Visuell vergleichen** — `referenz.png` und `ergebnis.png` nebeneinander oeffnen. Unterschiede zeigen Rendering-Probleme in libwebview.

4. **Gezielten Bereich pruefen** — Bei bekannten Problembereichen einen Y-Range-Screenshot machen:
   ```bash
   ./build.sh screenshot https://www.example.com 400-900 detail.png 1280x960
   ```

5. **Nach dem Fix erneut testen** — Code aendern, `./build.sh screenshot ...` wiederholen, neues Ergebnis mit Referenz vergleichen.

**Beispiel: CSS-Flexbox-Fix testen**
```bash
# 1. Referenz: User macht Screenshot von wikipedia.de in Chrome (referenz_wiki.png)
# 2. Vorher-Zustand:
./build.sh screenshot https://www.wikipedia.de vorher.png 1280x960
# 3. Fix in libs/libwebview/src/layout/flex.rs implementieren
# 4. Nachher-Zustand:
./build.sh screenshot https://www.wikipedia.de nachher.png 1280x960
# 5. Vergleich: nachher.png sollte naeher an referenz_wiki.png sein als vorher.png
```

**Lokale Test-HTML fuer isolierte Tests:**
```bash
# Eigene Test-Datei mit dem spezifischen CSS-Feature erstellen
cat > /tmp/flex-test.html << 'HTML'
<!DOCTYPE html>
<html><head><style>
.container { display: flex; gap: 20px; background: #eee; padding: 20px; }
.box { flex: 1; background: #4a90d9; color: white; padding: 40px; text-align: center; }
</style></head><body>
<div class="container">
  <div class="box">Box 1</div>
  <div class="box">Box 2</div>
  <div class="box">Box 3</div>
</div>
</body></html>
HTML

./build.sh screenshot file:///tmp/flex-test.html flex-test.png
```

**Wichtig**: surf-host rendert identisch zu anyOS Surf (gleicher Code-Pfad). Wenn es in surf-host korrekt aussieht, wird es auch in anyOS korrekt sein. Ausnahmen: Formular-Controls (Stubs im Host-Modus) und Subpixel-Font-Rendering (Greyscale statt LCD).

### W3C-Konformitaet

Bei Aenderungen an der Rendering-Engine (libwebview) muessen die W3C-Spezifikationen als verbindliche Referenz verwendet werden. Nicht nach dem Verhalten anderer Browser implementieren, sondern nach den Standards:

- **HTML-Parsing**: [HTML Living Standard](https://html.spec.whatwg.org/) — insbesondere der Parsing-Algorithmus (Tokenizer, Tree Construction, Error Handling). Fehlerhafte Dokumente muessen gemaess der Spec behandelt werden (z.B. implizite Tag-Schliessung, optional endende Tags wie `<p>`, `<li>`).
- **CSS-Parsing & Cascade**: [CSS Syntax Module](https://www.w3.org/TR/css-syntax-3/), [CSS Cascading and Inheritance](https://www.w3.org/TR/css-cascade-4/) — Selector-Matching, Specificity-Berechnung, Cascade-Reihenfolge (User-Agent → Author → Inline), `!important`, Vererbung.
- **Box Model & Layout**: [CSS Box Model](https://www.w3.org/TR/css-box-4/), [CSS Display](https://www.w3.org/TR/css-display-3/) — Margin-Collapsing, Padding, Border, Content-Box vs Border-Box.
- **Flexbox**: [CSS Flexible Box Layout](https://www.w3.org/TR/css-flexbox-1/) — Achsen, `flex-grow`/`flex-shrink`/`flex-basis`, Alignment, Wrapping, `order`, `gap`.
- **Grid**: [CSS Grid Layout](https://www.w3.org/TR/css-grid-1/) — Track-Sizing (fr, auto, minmax), Placement, Named Lines/Areas, Implicit Grid.
- **Inline Layout**: [CSS Inline Layout](https://www.w3.org/TR/css-inline-3/) — Line-Boxes, Baseline-Alignment, `vertical-align`, `line-height`.
- **Positioning**: [CSS Positioned Layout](https://www.w3.org/TR/css-position-3/) — `static`, `relative`, `absolute`, `fixed`, `sticky`, Containing Block, Stacking Context, `z-index`.
- **Text**: [CSS Text](https://www.w3.org/TR/css-text-3/) — `white-space`, `word-break`, `overflow-wrap`, `text-align`, `text-indent`, `text-transform`.
- **Farben & Einheiten**: [CSS Values and Units](https://www.w3.org/TR/css-values-4/) — `px`, `em`, `rem`, `%`, `vw`/`vh`, `calc()`, Farb-Syntax (`#rgb`, `rgb()`, `hsl()`, named colors).
- **Selektoren**: [Selectors Level 4](https://www.w3.org/TR/selectors-4/) — Combinators, Pseudo-Klassen (`:hover`, `:nth-child()`, `:not()`), Pseudo-Elemente (`::before`, `::after`).
- **JavaScript DOM API**: [DOM Living Standard](https://dom.spec.whatwg.org/) — `document.getElementById()`, `querySelector()`, `createElement()`, Event-Modell.

**Leitlinie**: Im Zweifelsfall immer die Spec lesen, nicht raten. Wenn die Spec ein bestimmtes Verhalten definiert, muss die Implementierung diesem folgen — auch wenn das Ergebnis sich von der Erwartung unterscheidet.

### TODO — Noch nicht implementiert

#### Prio 1: Rendering-Paritaet mit anyOS Surf
- [ ] **Formular-Controls rendern** — TextField, Checkbox, RadioButton, TextArea sind aktuell Stubs (unsichtbar). Im Host-Modus eigene Render-Funktion in Canvas implementieren (Rahmen, Platzhalter-Text, Checkbox-Quadrat)
- [ ] **CSS background-color auf Body/HTML** — Hintergrundfarbe des Dokuments wird nicht auf den gesamten Viewport angewendet. Viewport-Hintergrund muss aus der Cascade kommen statt hardcoded weiss
- [ ] **Subpixel Font-Rendering** — Aktuell nur Greyscale-AA. Optional LCD-Subpixel-Rendering aktivieren (libfont unterstuetzt es, nur `read_font_smoothing()` gibt im Host-Modus immer 1 zurueck)
- [ ] **CSS background-image: url(...)** — Background-Images werden nicht geladen. DOM-Walk muesste auch computed styles nach `background-image` URLs scannen

#### Prio 2: Ressourcen-Loading
- [ ] **CSS @import Kaskade** — Aktuell nur eine Ebene tief. Verschachtelte @imports (import in import) werden nicht verfolgt
- [ ] **data: URIs fuer Bilder** — `<img src="data:image/png;base64,...">` werden uebersprungen. Base64-Dekodierung + Bild-Dekodierung einbauen
- [ ] **`<picture>` / `srcset`** — Responsive Bilder werden ignoriert. Erstes `<source>` oder `srcset` Bild laden
- [ ] **CSS-Bilder via `<style>` Blocks** — Inline-CSS `background-image` URLs werden nicht gefetcht

#### Prio 3: Interaktiver Modus
- [ ] **Maus-Klick auf Links** — Klick-Events an libwebview weiterleiten, neue URL laden
- [ ] **URL-Eingabe** — Tastatureingabe fuer URL-Aenderung (aktuell nur Kommandozeile)
- [ ] **Formular-Eingabe** — TextField/TextArea Eingabe im Fenster-Modus
- [ ] **Fenster-Resize** — Viewport-Groesse anpassen wenn das Fenster vergroessert wird, relayout triggern
- [ ] **Zurueck/Vorwaerts** — Navigation-History

#### Prio 4: CSS Grid Verbesserungen (Wikipedia-Artikel-Layout)

Die Wikipedia-Artikel-Seiten (de.wikipedia.org) verwenden CSS Grid mit `grid-template-areas` fuer das Seitenlayout. Aktueller Stand:

**Bereits implementiert:**
- [x] `grid-template` Shorthand (rows / columns Splitting)
- [x] `grid-template-areas` Parsing (quoted Strings → GridArea Structs)
- [x] `GridLine::Named` Variante fuer benannte Grid-Areas
- [x] Named Area Resolution in `layout_grid()` (Case-sensitive per W3C CSS Grid §7.3)
- [x] `rem`/`em` Units in Grid Track Sizing
- [x] `minmax()` in Track-Listen (nutzt max-Wert)
- [x] `min-content`/`max-content` Keywords (behandelt als `auto`)
- [x] Whitespace-Splitting das Klammern respektiert (`split_whitespace_respecting_parens`)

**Noch zu fixen (Wikipedia de.wikipedia.org/wiki/* Artikel):**
- [ ] **Leerer Header-Bereich** — ~3500px leerer Raum ueber dem Artikel. Ursache: `.vector-column-start` (Sidebar/TOC) und `.vector-header` erzeugen grosse leere Boxen obwohl sie per CSS unsichtbar sein sollten. Grid-Areas werden korrekt geparst, aber Items die `grid-area: columnStart` haben werden moeglicherweise nicht korrekt in Spalte 1 platziert
- [ ] **`visibility: hidden` Elemente** — Elemente mit `visibility: hidden` oder `display: none` via MediaWiki JS nehmen Platz ein. Pruefen ob `@media` Queries und JS-gesteuerte Klassen korrekt angewandt werden
- [ ] **Grid Item Auto-Placement mit Named Areas** — Items ohne `grid-area` muessen korrekt in freie Zellen platziert werden (nicht ueberlappend mit benannten Items)
- [ ] **Infobox-Tabelle Breite** — Die Infobox (float: right) ist zu breit/schmal relativ zum Content

**Test-Workflow:**
```bash
cd tools/surf-host
# Artikel-Seite rendern:
./build.sh screenshot https://de.wikipedia.org/wiki/AC/DC acdc.png 1280x960 0-960
# Content-Bereich (y-Offset ueberspringt leeren Header):
./build.sh screenshot https://de.wikipedia.org/wiki/AC/DC acdc_content.png 1280x960 4000-4960
# Full-page Screenshot:
./build.sh screenshot https://de.wikipedia.org/wiki/AC/DC acdc_full.png full 1280x960
```

#### Prio 5: CSS Rendering Engine Verbesserungen

**Flexbox (CSS Flexbox Level 1):**
- [x] Flex base size = max-content (§9.2 Case E)
- [x] `margin: auto` auf Cross-Axis vor `align-self` (§8.1)
- [x] `flex-grow`/`flex-shrink` Free-Space mit Gaps
- [x] Anonymous Flex Items fuer Text-Nodes (§4)
- [x] `<input type="hidden">` → `display: none` (HTML UA Spec)
- [x] `font` Shorthand Parsing
- [ ] **§9.7 Freeze/Unfreeze Loop** — Grow/Shrink ist Single-Pass statt iterativem Freeze-Algorithmus
- [ ] **§4.5 Automatic Minimum Size** — `min-width: auto` fuer Flex-Items (min-content als Untergrenze)
- [ ] **Nested Flex** — Flex-Items die selbst Flex-Container sind: korrekte Shrink-to-Fit Messung

**Rendering:**
- [x] Border-Radius (per-pixel Distanz-Check gegen Kreis-Ecken)
- [x] Border-Style Varianten (dashed, dotted, double, groove, ridge, inset, outset)
- [x] Box-Shadow (multi-pass Blur, inset)
- [x] Text-Shadow (multi-layer)
- [x] Linear Gradients (beliebige Winkel, Farbinterpolation)
- [x] Background-Image `url()` Rendering
- [x] Text-Decoration Sub-Properties (color, style, thickness, underline-offset)
- [x] Z-Index Stacking (Display-Liste nach z_index+y sortiert)
- [ ] **Border-Radius Clipping** — Ecken werden gezeichnet aber Kinder-Content wird nicht geclippt
- [ ] **CSS filter** — Werte geparst (blur, grayscale, etc.) aber nicht im Renderer angewandt
- [ ] **clip-path** — Werte geparst aber nicht im Renderer angewandt
- [ ] **Overflow: scroll/auto** — Clipping funktioniert, aber keine Scrollbars

**Selektoren:**
- [x] `:is()`, `:where()`, `:has()` (shallow), `:focus-visible`, `:placeholder-shown`
- [x] `@supports` Rules (Property-Existenz-Check)
- [ ] **`:not()` mit Selektor-Listen** — Aktuell nur single SimpleSelector
- [ ] **`::before`/`::after` mit `content: counter()`** — CSS Counters nicht in Content aufgeloest

**Properties (geparst aber noch nicht angewandt):**
- [ ] `animation` / `transition` — Parsing vorhanden, keine Laufzeit-Animation
- [ ] `transform: rotate()/scale()` — Nur `translate()` implementiert
- [ ] `cursor` — Geparst aber nicht an Compositor weitergereicht
- [ ] `table-layout: fixed` — Geparst aber Table-Layout immer `auto`

#### Prio 6: Erweiterte Features
- [ ] **HTTP/2** — ureq unterstuetzt nur HTTP/1.1. Fuer moderne Seiten (multiplexing, server push) waere reqwest oder hyper noetig
- [ ] **Cookie-Persistenz** — Cookies zwischen Seitenladungen speichern
- [ ] **JavaScript-Netzwerk-APIs** — fetch(), XMLHttpRequest Responses an libwebview zurueckliefern (aktuell werden JS-HTTP-Requests ignoriert)
- [ ] **WebSocket-Support** — JS WebSocket-Verbindungen ueber Host-Netzwerk
- [ ] **Automatisierte Tests** — CI-Integration: URL laden, Screenshot vergleichen mit Referenz-Bild (Pixel-Diff)
