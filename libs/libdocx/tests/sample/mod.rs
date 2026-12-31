//! A file as Word writes it, with a little of everything.
use libopc::Builder;

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;
const T: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.";

pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15,
    0xC4, 0x89, 0, 0, 0, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0, 5, 0, 1, 0xFF, 0x56, 0xC7, 0x2F, 0x0D, 0,
    0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn root(name: &str, inner: &str) -> Vec<u8> {
    format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{name} {W}>{inner}</w:{name}>"#).into_bytes()
}

const STYLES: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/><w:sz w:val="22"/><w:lang w:val="de-DE"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>
<w:latentStyles w:count="2"><w:lsdException w:name="Normal"/></w:latentStyles>
<w:style w:type="paragraph" w:styleId="berschrift1"><w:name w:val="heading 1"/><w:basedOn w:val="Standard"/><w:next w:val="Standard"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:numPr><w:numId w:val="3"/></w:numPr><w:spacing w:before="240" w:after="0"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:rFonts w:asciiTheme="majorHAnsi"/><w:b/><w:color w:val="2F5496" w:themeColor="accent1"/><w:sz w:val="32"/></w:rPr></w:style>
<w:style w:type="paragraph" w:default="1" w:styleId="Standard"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="character" w:styleId="Fett"><w:name w:val="Strong"/><w:qFormat/><w:rPr><w:b/></w:rPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="NormaleTabelle"><w:name w:val="Normal Table"/><w:semiHidden/><w:tblPr><w:tblCellMar><w:left w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>
<w:style w:type="table" w:styleId="Gitter"><w:name w:val="Grid"/><w:basedOn w:val="NormaleTabelle"/><w:pPr><w:spacing w:after="0"/></w:pPr><w:tblPr><w:tblStyleRowBandSize w:val="1"/><w:tblBorders><w:top w:val="single" w:sz="8" w:color="FF0000"/><w:insideH w:val="single" w:sz="4"/></w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:color w:val="FFFFFF"/></w:rPr><w:tcPr><w:shd w:val="clear" w:fill="4472C4"/></w:tcPr></w:tblStylePr><w:tblStylePr w:type="band1Horz"><w:tcPr><w:shd w:val="clear" w:fill="D9E2F3"/></w:tcPr></w:tblStylePr></w:style>"#;

const NUMBERING: &str = r#"<w:abstractNum w:abstractNumId="5"><w:multiLevelType w:val="hybridMultilevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="&#xF0B7;"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr><w:rPr><w:rFonts w:ascii="Symbol" w:hAnsi="Symbol"/></w:rPr></w:lvl></w:abstractNum>
<w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:pStyle w:val="berschrift1"/><w:lvlText w:val="%1."/><w:pPr><w:ind w:left="432" w:hanging="432"/></w:pPr></w:lvl><w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2"/></w:lvl></w:abstractNum>
<w:num w:numId="2"><w:abstractNumId w:val="5"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="7"/></w:num><w:num w:numId="4"><w:abstractNumId w:val="7"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num><w:num w:numId="6"><w:abstractNumId w:val="7"/><w:lvlOverride w:ilvl="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1)"/></w:lvl></w:lvlOverride></w:num>"#;

pub fn inline_picture(id: &str, extra: &str) -> String {
    format!(r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="952500" cy="476250"/><wp:docPr id="1" name="Bild 1" descr="Ein &quot;Bild&quot;"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="x"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{id}"/><a:srcRect l="10000" b="5000"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>{extra}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#)
}

pub fn body() -> String {
    let picture = inline_picture("rIdPic", r#"<a:xfrm rot="5400000"/>"#);
    format!(r##"<w:background w:color="FFFFEE"/><w:body>
<w:p w:rsidR="001"><w:pPr><w:pStyle w:val="berschrift1"/></w:pPr><w:bookmarkStart w:id="0" w:name="Anfang"/><w:r><w:t>Titel</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>
<w:p><w:pPr><w:jc w:val="both"/><w:ind w:left="720" w:right="360" w:firstLine="284"/><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9000"/></w:tabs><w:pBdr><w:bottom w:val="single" w:sz="12" w:space="1" w:color="auto"/></w:pBdr></w:pPr><w:r><w:t xml:space="preserve">Normal </w:t></w:r><w:proofErr w:type="spellStart"/><w:r><w:rPr><w:b/><w:i/><w:u w:val="wave"/><w:color w:val="C00000"/><w:highlight w:val="yellow"/><w:sz w:val="28"/></w:rPr><w:t>bunt</w:t></w:r><w:r><w:rPr><w:rStyle w:val="Fett"/><w:shd w:val="pct50" w:color="000000" w:fill="FFFFFF"/><w:vertAlign w:val="superscript"/></w:rPr><w:t>hoch</w:t><w:tab/><w:t>12</w:t><w:br/><w:t>neue Zeile</w:t><w:noBreakHyphen/><w:softHyphen/></w:r></w:p>
<w:p><w:r><w:t xml:space="preserve">Siehe </w:t></w:r><w:hyperlink r:id="rIdWeb" w:history="1"><w:r><w:t>das Netz</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve"> und </w:t></w:r><w:hyperlink w:anchor="Anfang"><w:r><w:t>oben</w:t></w:r></w:hyperlink><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGEREF Anfang \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:fldSimple w:instr=" NUMPAGES  \* MERGEFORMAT "><w:r><w:t>3</w:t></w:r></w:fldSimple></w:p>
<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Titel</w:t></w:r></w:p><w:p><w:r><w:t>noch einer</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>Punkt</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="berschrift1"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="0"/></w:numPr></w:pPr><w:r><w:t>ohne Nummer</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="4"/></w:numPr></w:pPr><w:r><w:t>fünf</w:t></w:r><w:commentRangeStart w:id="9"/><w:r><w:t>bemerkt</w:t></w:r><w:commentRangeEnd w:id="9"/><w:r><w:commentReference w:id="9"/></w:r><w:r><w:footnoteReference w:id="2"/></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="6"/></w:numPr></w:pPr><w:r>{picture}</w:r><w:r><w:lastRenderedPageBreak/><w:br w:type="page"/></w:r></w:p>
<w:p><w:r><w:t>Formel: </w:t></w:r><m:oMath><m:r><m:t>a+b</m:t></m:r></m:oMath><w:r><w:drawing><wp:inline><wp:extent cx="100" cy="100"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rIdChart"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r><w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wps:wsp/></w:drawing></mc:Choice><mc:Fallback/></mc:AlternateContent></w:r></w:p>
<w:tbl><w:tblPr><w:tblStyle w:val="Gitter"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="0420"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>
<w:tr><w:trPr><w:cantSplit/><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:tcW w:w="6000" w:type="dxa"/><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>Kopf</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:vMerge w:val="restart"/><w:shd w:val="clear" w:fill="00FF00"/><w:vAlign w:val="center"/></w:tcPr><w:p/></w:tc></w:tr>
<w:tr><w:trPr><w:trHeight w:val="600" w:hRule="exact"/></w:trPr><w:tc><w:tcPr><w:noWrap/><w:tcBorders><w:left w:val="single" w:sz="24" w:color="0000FF"/></w:tcBorders><w:tcMar><w:top w:w="50" w:type="dxa"/></w:tcMar></w:tcPr><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="500"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>innen</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/></w:tc><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>
<w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rIdHead"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="1417" w:bottom="1134" w:left="1417" w:header="708" w:footer="708" w:gutter="0"/><w:cols w:num="2" w:space="708" w:sep="1"/><w:docGrid w:linePitch="360"/></w:sectPr></w:pPr></w:p>
<w:p><w:r><w:t>Ende</w:t></w:r></w:p>
<w:sectPr><w:headerReference w:type="default" r:id="rIdHead"/><w:footerReference w:type="first" r:id="rIdFoot"/><w:type w:val="oddPage"/><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1000" w:right="1000" w:bottom="1000" w:left="1000" w:header="500" w:footer="500" w:gutter="100"/><w:pgNumType w:fmt="lowerRoman" w:start="4"/><w:titlePg/></w:sectPr></w:body>"##)
}

pub fn file(body: &str, macros: bool) -> Vec<u8> {
    let mut b = Builder::opc();
    let main = "word/document.xml";
    let kind = if macros { "application/vnd.ms-word.document.macroEnabled.main+xml".into() } else { format!("{T}document.main+xml") };
    b.relate("", "officeDocument", main);
    b.relate("", "core-properties", "docProps/core.xml");
    b.relate("", "extended-properties", "docProps/app.xml");
    b.add("docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml", b"<Properties/>".to_vec());
    b.add("docProps/core.xml", "application/vnd.openxmlformats-package.core-properties+xml", br#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>Probe &amp; Test</dc:title><cp:category>Brief</cp:category><dcterms:created xsi:type="dcterms:W3CDTF">2026-12-31T18:35:00Z</dcterms:created></cp:coreProperties>"#.to_vec());
    // The ids of the text are made by hand, so the relationships are a part like any other.
    let relations = [
        ("rIdStyles", "styles", "styles.xml"), ("rIdNum", "numbering", "numbering.xml"), ("rIdSet", "settings", "settings.xml"),
        ("rIdTheme", "theme", "theme/theme1.xml"), ("rIdPic", "image", "media/image1.png"), ("rIdHead", "header", "header1.xml"),
        ("rIdFoot", "footer", "footer1.xml"), ("rIdNotes", "footnotes", "footnotes.xml"), ("rIdCom", "comments", "comments.xml"),
        ("rIdChart", "chart", "charts/chart1.xml"), ("rIdVba", "vbaProject", "vbaProject.bin"),
    ];
    let base = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
    let mut links = String::from(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for (id, kind, target) in relations {
        links += &format!(r#"<Relationship Id="{id}" Type="{base}{kind}" Target="{target}"/>"#);
    }
    links += &format!(r#"<Relationship Id="rIdWeb" Type="{base}hyperlink" Target="https://example.org/?a=1&amp;b=2" TargetMode="External"/></Relationships>"#);
    b.add("word/_rels/document.xml.rels", "application/vnd.openxmlformats-package.relationships+xml", links.into_bytes());
    b.add(main, &kind, root("document", body));
    b.add("word/styles.xml", &format!("{T}styles+xml"), root("styles", STYLES));
    b.add("word/numbering.xml", &format!("{T}numbering+xml"), root("numbering", NUMBERING));
    b.add("word/settings.xml", &format!("{T}settings+xml"), root("settings", r#"<w:zoom w:percent="100"/><w:defaultTabStop w:val="708"/><w:characterSpacingControl w:val="doNotCompress"/>"#));
    b.add("word/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", br#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme name="x"><a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#.to_vec());
    b.add("word/media/image1.png", "image/png", PNG.to_vec());
    b.add("word/charts/chart1.xml", "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", b"<chart/>".to_vec());
    b.relate("word/charts/chart1.xml", "package", "word/embeddings/daten.xlsx");
    b.add("word/embeddings/daten.xlsx", "application/xlsx", b"PK-daten".to_vec());
    b.add("word/vbaProject.bin", "application/vnd.ms-office.vbaProject", vec![1; 300]);
    b.add("word/header1.xml", &format!("{T}header+xml"), root("hdr", r#"<w:p><w:r><w:t xml:space="preserve">Seite </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#));
    b.add("word/footer1.xml", &format!("{T}footer+xml"), root("ftr", "<w:p><w:r><w:t>Fuß</w:t></w:r></w:p>"));
    b.add("word/footnotes.xml", &format!("{T}footnotes+xml"), root("footnotes", r#"<w:footnote w:type="separator" w:id="0"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Die Note</w:t></w:r></w:p></w:footnote>"#));
    b.add("word/comments.xml", &format!("{T}comments+xml"), root("comments", r#"<w:comment w:id="9" w:author="A" w:date="2026-01-02T03:04:05Z"><w:p><w:r><w:annotationRef/></w:r><w:r><w:t>Aha</w:t></w:r></w:p></w:comment>"#));
    b.finish().unwrap()
}
