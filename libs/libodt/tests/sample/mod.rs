//! A file with a little of everything.

use libopc::Builder;

pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR\0\0\0\x60\0\0\0\x30\x08\x02\0\0\0\0\0\0\0";

const SPACES: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:config="urn:oasis:names:tc:opendocument:xmlns:config:1.0" office:version="1.3""#;

pub fn styles() -> String {
    format!(r##"<office:document-styles {SPACES}>
<office:font-face-decls><style:font-face style:name="F1" svg:font-family="'Liberation Serif', serif"/></office:font-face-decls>
<office:styles>
<style:default-style style:family="paragraph"><style:paragraph-properties style:tab-stop-distance="1.25cm"/><style:text-properties style:font-name="F1" fo:font-size="12pt" fo:language="de" fo:country="DE"/></style:default-style>
<style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Heading" style:next-style-name="Text_20_body" style:default-outline-level="1"><style:text-properties fo:font-size="130%" fo:font-weight="bold" fo:color="#2f5496"/></style:style>
<style:style style:name="Standard" style:family="paragraph"/>
<style:style style:name="Heading" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:margin-top="12pt" fo:margin-bottom="6pt" fo:keep-with-next="always"/><style:text-properties fo:font-size="14pt"/></style:style>
<style:style style:name="Text_20_body" style:display-name="Text body" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:line-height="115%" fo:margin-left="1cm" fo:orphans="2" fo:widows="2"><style:tab-stops><style:tab-stop style:position="2cm" style:type="right" style:leader-style="dotted" style:leader-text="."/></style:tab-stops></style:paragraph-properties></style:style>
<style:style style:name="Strong" style:family="text"><style:text-properties fo:font-weight="bold"/></style:style>
<style:style style:name="Graphics" style:family="graphic"><style:graphic-properties style:wrap="none"/></style:style>
<text:outline-style style:name="Outline"><text:outline-level-style text:level="1" style:num-format="I" style:num-suffix="."/></text:outline-style>
<text:list-style style:name="Points"><text:list-level-style-bullet text:level="1" text:bullet-char="•"><style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" fo:text-indent="-0.5cm" fo:margin-left="1cm"/></style:list-level-properties></text:list-level-style-bullet></text:list-style>
</office:styles>
<office:automatic-styles>
<style:page-layout style:name="pm1"><style:page-layout-properties fo:page-width="21cm" fo:page-height="29.7cm" fo:margin-top="1cm" fo:margin-bottom="2cm" fo:margin-left="2cm" fo:margin-right="2cm" style:num-format="1" fo:background-color="#ffffee"/><style:header-style><style:header-footer-properties fo:min-height="1.5cm" fo:margin-bottom="0.5cm"/></style:header-style></style:page-layout>
<style:page-layout style:name="pm2"><style:page-layout-properties fo:page-width="29.7cm" fo:page-height="21cm" fo:margin="2cm" style:num-format="i"/></style:page-layout>
<style:style style:name="MP1" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:text-align="center"/></style:style>
</office:automatic-styles>
<office:master-styles>
<style:master-page style:name="Standard" style:page-layout-name="pm1"><style:header><text:p text:style-name="MP1">Seite <text:page-number text:select-page="current">1</text:page-number></text:p></style:header><style:header-left><text:p>links</text:p></style:header-left></style:master-page>
<style:master-page style:name="Quer" style:page-layout-name="pm2"/>
<style:master-page style:name="Unused" style:page-layout-name="pm2"><style:footer><text:p text:style-name="MP1">nie</text:p></style:footer></style:master-page>
</office:master-styles></office:document-styles>"##)
}

pub fn body() -> String {
    r##"<text:sequence-decls><text:sequence-decl text:display-outline-level="0" text:name="Table"/></text:sequence-decls>
<text:h text:style-name="Heading_20_1" text:outline-level="1"><text:bookmark-start text:name="Anfang"/>Titel<text:bookmark-end text:name="Anfang"/></text:h>
<text:p text:style-name="P1">Normal  <text:s text:c="2"/><text:span text:style-name="T1">bunt</text:span> <text:span text:style-name="Strong">fett <text:span text:style-name="T2">hoch</text:span></text:span><text:tab/>a<text:line-break/>b</text:p>
<text:p text:style-name="Text_20_body"><text:a xlink:type="simple" xlink:href="https://example.org/?a=1&amp;b=2">Netz</text:a> auf <text:bookmark-ref text:reference-format="page" text:ref-name="Anfang">1</text:bookmark-ref> am <text:date style:data-style-name="N1" text:date-value="2026-12-31">31.12.2026</text:date>, <text:sequence text:ref-name="r" text:name="Table" text:formula="ooow:Table+1" style:num-format="1">1</text:sequence></text:p>
<text:list xml:id="l1" text:style-name="Points"><text:list-item><text:p>eins</text:p><text:p>dazu</text:p><text:list><text:list-item><text:p>innen</text:p></text:list-item></text:list></text:list-item><text:list-item><text:p>zwei</text:p></text:list-item></text:list>
<text:list xml:id="l2" text:style-name="L1"><text:list-item text:start-value="5"><text:p>a</text:p></text:list-item></text:list>
<text:p>dazwischen</text:p>
<text:list text:continue-list="l2" text:style-name="L1"><text:list-item><text:p>b</text:p></text:list-item></text:list>
<text:table-of-content text:style-name="S1" text:name="Inhalt"><text:table-of-content-source text:outline-level="3"/><text:index-body><text:p>Titel 1</text:p></text:index-body></text:table-of-content>
<text:p>Mit<text:note text:id="n" text:note-class="footnote"><text:note-citation>1</text:note-citation><text:note-body><text:p>Die Note</text:p></text:note-body></text:note> <office:annotation office:name="c"><dc:creator>A</dc:creator><dc:date>2026-01-02T03:04:05</dc:date><text:p>Aha</text:p></office:annotation>Wort<office:annotation-end office:name="c"/> <draw:frame draw:style-name="G1" text:anchor-type="as-char" svg:width="2cm" svg:height="1cm"><draw:image xlink:href="Pictures/a.png" xlink:type="simple"/><svg:desc>Ein "Bild"</svg:desc></draw:frame><draw:frame draw:style-name="G2" text:anchor-type="paragraph" svg:x="1cm" svg:width="2cm" svg:height="1cm"><draw:image xlink:href="Pictures/a.png" xlink:type="simple"/></draw:frame><draw:frame text:anchor-type="as-char" svg:width="1cm" svg:height="1cm"><draw:object xlink:href="./Object 1" xlink:type="simple"/><draw:image xlink:href="./ObjectReplacements/Object 1"/></draw:frame><draw:line draw:style-name="G3" svg:x1="0cm" svg:x2="1cm"/></text:p>
<table:table table:name="T" table:style-name="Ta"><table:table-column table:style-name="Co" table:number-columns-repeated="3"/><table:table-header-rows><table:table-row><table:table-cell table:style-name="Ce" table:number-columns-spanned="2"><text:p>Kopf</text:p></table:table-cell><table:covered-table-cell/><table:table-cell table:style-name="Ce" table:number-rows-spanned="2"><text:p>c</text:p></table:table-cell></table:table-row></table:table-header-rows><table:table-row table:style-name="Ro"><table:table-cell><text:p>a</text:p></table:table-cell><table:table-cell><text:p>b</text:p></table:table-cell><table:covered-table-cell/></table:table-row></table:table>
<text:section text:style-name="S2" text:name="Spalten"><text:p>zwei Spalten</text:p></text:section>
<text:section text:style-name="S1" text:name="Rest" text:protected="true"><text:p text:style-name="P3">wieder eine</text:p></text:section>
<text:p text:style-name="P2">quer</text:p>"##.into()
}

pub fn content(body: &str) -> String {
    format!(r##"<office:document-content {SPACES}><office:automatic-styles>
<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Text_20_body"><style:paragraph-properties fo:text-align="justify" fo:text-indent="0.5cm" fo:border-bottom="1.5pt solid #ff0000" fo:padding="0.1cm" fo:background-color="#eeeeee"/><style:text-properties fo:font-style="italic"/></style:style>
<style:style style:name="P2" style:family="paragraph" style:parent-style-name="Standard" style:master-page-name="Quer"><style:paragraph-properties style:page-number="4"/></style:style>
<style:style style:name="P3" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:break-before="page"/></style:style>
<style:style style:name="T1" style:family="text"><style:text-properties fo:color="#c00000" fo:font-size="14pt" style:text-underline-style="wave" fo:background-color="#ffff00"/></style:style>
<style:style style:name="T2" style:family="text"><style:text-properties style:text-position="super 58%" fo:language="en" fo:country="US"/></style:style>
<style:style style:name="Ta" style:family="table"><style:table-properties style:width="9cm" table:align="center"/></style:style>
<style:style style:name="Co" style:family="table-column"><style:table-column-properties style:column-width="3cm"/></style:style>
<style:style style:name="Ro" style:family="table-row"><style:table-row-properties style:min-row-height="1cm"/></style:style>
<style:style style:name="Ce" style:family="table-cell"><style:table-cell-properties fo:border="0.5pt solid #0000ff" fo:padding="0.1cm" fo:background-color="#ddddff" style:vertical-align="middle"/></style:style>
<style:style style:name="S1" style:family="section"><style:section-properties style:editable="false"/></style:style>
<style:style style:name="S2" style:family="section"><style:section-properties><style:columns fo:column-count="2" fo:column-gap="1cm"/></style:section-properties></style:style>
<style:style style:name="G1" style:family="graphic" style:parent-style-name="Graphics"><style:graphic-properties fo:clip="rect(0cm, 0.254cm, 0.254cm, 0cm)"/></style:style>
<style:style style:name="G2" style:family="graphic"><style:graphic-properties style:wrap="parallel" style:horizontal-pos="from-left" style:horizontal-rel="page" style:vertical-pos="top" fo:margin-left="0.2cm"/></style:style>
<style:style style:name="G3" style:family="graphic"><style:graphic-properties svg:stroke-color="#00ff00"/></style:style>
<text:list-style style:name="L1"><text:list-level-style-number text:level="1" style:num-format="a" style:num-suffix=")"><style:list-level-properties text:space-before="0.5cm" text:min-label-width="0.5cm"/></text:list-level-style-number></text:list-style>
<number:date-style style:name="N1"><number:day number:style="long"/><number:text>.</number:text><number:month number:style="long"/><number:text>.</number:text><number:year number:style="long"/></number:date-style>
</office:automatic-styles><office:body><office:text>{body}</office:text></office:body></office:document-content>"##)
}

pub fn file(body: &str) -> Vec<u8> {
    let mut all = Builder::odf("application/vnd.oasis.opendocument.text", "1.3");
    let xml = |text: String| text.into_bytes();
    all.add("content.xml", "text/xml", xml(content(body)));
    all.add("styles.xml", "text/xml", xml(styles()));
    all.add("meta.xml", "text/xml", xml(format!(r#"<office:document-meta {SPACES}><office:meta><dc:title>Probe &amp; Test</dc:title><meta:initial-creator>A</meta:initial-creator><meta:keyword>eins</meta:keyword><meta:keyword>zwei</meta:keyword><meta:creation-date>2026-12-31T18:35:00</meta:creation-date><meta:user-defined meta:name="Akte">7</meta:user-defined><meta:document-statistic meta:page-count="3"/></office:meta></office:document-meta>"#)));
    all.add("settings.xml", "text/xml", xml(format!(r#"<office:document-settings {SPACES} xmlns:ooo="http://openoffice.org/2004/office"><office:settings><config:config-item-set config:name="ooo:configuration-settings"><config:config-item config:name="AddParaTableSpacing" config:type="boolean">false</config:config-item></config:config-item-set></office:settings></office:document-settings>"#)));
    all.add("Pictures/a.png", "image/png", PNG.to_vec());
    all.add("Object 1/content.xml", "text/xml", b"<math xmlns=\"http://www.w3.org/1998/Math/MathML\"/>".to_vec());
    all.add("ObjectReplacements/Object 1", "", vec![1, 2, 3]);
    all.add("Basic/script-lc.xml", "text/xml", b"<a/>".to_vec());
    all.finish().unwrap()
}
