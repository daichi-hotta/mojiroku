//! Pack a Word file (.docx): a ZIP file with a few fixed XML parts around the given body.

use std::collections::BTreeSet;
use std::io::{Seek, Write};

use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

use crate::error::{CoreError, Result};
use crate::lang::Lang;

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// A4 with margins of 25 mm, in twentieths of a point.
const SECTION: &str = r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="1417" w:bottom="1417" w:left="1417" w:header="709" w:footer="709" w:gutter="0"/></w:sectPr>"#;

/// Write a Word file. `document_body` is the inner XML of `<w:body>` without `<w:sectPr>`; its
/// text must already be escaped. `title` is plain text for the properties of the file.
pub fn write_docx(
    document_body: &str,
    title: &str,
    lang: Lang,
    out: impl Write + Seek,
) -> Result<()> {
    if document_body.contains("</w:body") || document_body.contains("<w:sectPr") {
        return Err(CoreError::Io("docx: the text would leave the body".into()));
    }
    if !document_body.chars().all(allowed_in_xml) {
        return Err(CoreError::Io("docx: a character XML does not allow".into()));
    }
    let document = format!(
        r#"{XML}<w:document {W} xmlns:r="{REL}"><w:body>{document_body}{SECTION}</w:body></w:document>"#
    );
    let parts = [
        ("[Content_Types].xml", content_types()),
        ("_rels/.rels", package_rels()),
        ("docProps/core.xml", core_properties(title, lang)),
        ("word/document.xml", document),
        ("word/_rels/document.xml.rels", document_rels()),
        ("word/styles.xml", styles(lang)),
        ("word/numbering.xml", numbering(document_body)),
    ];
    let io = |e: &dyn std::fmt::Display| CoreError::Io(format!("docx: {e}"));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut zip = ZipWriter::new(out);
    for (name, xml) in parts {
        zip.start_file(name, options).map_err(|e| io(&e))?;
        zip.write_all(xml.as_bytes()).map_err(|e| io(&e))?;
    }
    let mut out = zip.finish().map_err(|e| io(&e))?;
    out.flush().map_err(|e| io(&e))
}

fn language_tag(lang: Lang) -> &'static str {
    match lang {
        Lang::Ja => "ja-JP",
        Lang::En => "en-US",
    }
}

/// Whether XML 1.0 allows the character. A `char` is never a surrogate.
fn allowed_in_xml(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r') || (c >= ' ' && !matches!(c, '\u{FFFE}' | '\u{FFFF}'))
}

/// Escape text for XML and leave out the characters that XML 1.0 does not allow.
fn escape(text: &str) -> String {
    text.chars()
        .filter(|&c| allowed_in_xml(c))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn content_types() -> String {
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let package = "application/vnd.openxmlformats-package";
    format!(
        r#"{XML}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" ContentType="{package}.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/docProps/core.xml" ContentType="{package}.core-properties+xml"/><Override PartName="/word/document.xml" ContentType="{word}.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="{word}.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="{word}.numbering+xml"/></Types>"#
    )
}

fn package_rels() -> String {
    format!(
        r#"{XML}<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="{PACKAGE}/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
    )
}

fn document_rels() -> String {
    format!(
        r#"{XML}<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{REL}/numbering" Target="numbering.xml"/></Relationships>"#
    )
}

fn core_properties(title: &str, lang: Lang) -> String {
    format!(
        r#"{XML}<cp:coreProperties xmlns:cp="{PACKAGE}/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title><dc:language>{}</dc:language></cp:coreProperties>"#,
        escape(title),
        language_tag(lang)
    )
}

fn styles(lang: Lang) -> String {
    // The East Asian language stays Japanese: it chooses the shapes of the kanji.
    let mut xml = format!(
        r#"{XML}<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Yu Gothic" w:cs="Calibri"/><w:sz w:val="21"/><w:szCs w:val="21"/><w:lang w:val="{}" w:eastAsia="ja-JP"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>"#,
        language_tag(lang)
    );
    // Sizes are in half points. An outline level puts a heading into Word's navigation.
    for (id, name, size, outline) in [
        ("Title", "Title", 36, ""),
        ("Heading1", "heading 1", 30, r#"<w:outlineLvl w:val="0"/>"#),
        ("Heading2", "heading 2", 26, r#"<w:outlineLvl w:val="1"/>"#),
        ("Heading3", "heading 3", 23, r#"<w:outlineLvl w:val="2"/>"#),
    ] {
        xml += &format!(
            r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/>{outline}</w:pPr><w:rPr><w:b/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/></w:rPr></w:style>"#
        );
    }
    xml += r#"<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="60"/><w:ind w:left="720"/></w:pPr></w:style>"#;
    xml += r#"<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>"#;
    let borders: String = ["top", "left", "bottom", "right", "insideH", "insideV"]
        .map(|side| format!(r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="auto"/>"#))
        .concat();
    xml + &format!(
        r#"<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblBorders>{borders}</w:tblBorders></w:tblPr></w:style></w:styles>"#
    )
}

/// Number 1 is the bullets. Every number from 2 on that the body uses is a numbered list of its
/// own that starts at 1. Both kinds have four levels.
fn numbering(document_body: &str) -> String {
    let mut xml = format!("{XML}<w:numbering {W}>");
    for (id, format) in [(1, "bullet"), (2, "decimal")] {
        xml += &format!(
            r#"<w:abstractNum w:abstractNumId="{id}"><w:multiLevelType w:val="hybridMultilevel"/>"#
        );
        for level in 0..4 {
            let text = match id {
                1 => ["•", "◦", "▪", "•"][level].to_owned(),
                _ => format!("%{}.", level + 1),
            };
            let left = 420 * (level + 1);
            xml += &format!(
                r#"<w:lvl w:ilvl="{level}"><w:start w:val="1"/><w:numFmt w:val="{format}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{left}" w:hanging="420"/></w:pPr></w:lvl>"#
            );
        }
        xml += "</w:abstractNum>";
    }
    xml += r#"<w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num>"#;
    let restart = ["0", "1", "2", "3"]
        .map(|level| {
            format!(
                r#"<w:lvlOverride w:ilvl="{level}"><w:startOverride w:val="1"/></w:lvlOverride>"#
            )
        })
        .concat();
    let used: BTreeSet<u32> = document_body
        .split(r#"<w:numId w:val=""#)
        .skip(1)
        .filter_map(|rest| rest.split('"').next()?.parse().ok())
        .filter(|&id| id >= 2)
        .collect();
    for id in used {
        xml += &format!(r#"<w:num w:numId="{id}"><w:abstractNumId w:val="2"/>{restart}</w:num>"#);
    }
    xml + "</w:numbering>"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};

    const BODY: &str = "<w:p><w:r><w:t>決定事項</w:t></w:r></w:p>";

    fn written(title: &str, lang: Lang) -> zip::ZipArchive<Cursor<Vec<u8>>> {
        let mut out = Cursor::new(Vec::new());
        write_docx(BODY, title, lang, &mut out).unwrap();
        zip::ZipArchive::new(out).unwrap()
    }

    fn part(file: &mut zip::ZipArchive<Cursor<Vec<u8>>>, name: &str) -> String {
        let mut xml = String::new();
        let mut part = file.by_name(name).unwrap();
        part.read_to_string(&mut xml).unwrap();
        xml
    }

    #[test]
    fn writes_every_part_with_the_body_in_its_place() {
        let mut file = written("定例", Lang::Ja);
        let names = [
            "[Content_Types].xml",
            "_rels/.rels",
            "docProps/core.xml",
            "word/document.xml",
            "word/_rels/document.xml.rels",
            "word/styles.xml",
            "word/numbering.xml",
        ];
        assert_eq!(file.len(), names.len());
        for name in names {
            assert!(part(&mut file, name).starts_with(XML), "{name}");
        }
        let document = part(&mut file, "word/document.xml");
        assert!(document.contains(&format!("<w:body>{BODY}<w:sectPr>")));
        assert!(document.ends_with("</w:sectPr></w:body></w:document>"));
        let styles = part(&mut file, "word/styles.xml");
        for id in "Title Heading1 Heading2 Heading3 ListParagraph TableGrid".split(' ') {
            assert!(styles.contains(&format!(r#"w:styleId="{id}""#)), "{id}");
        }
        let numbering = part(&mut file, "word/numbering.xml");
        assert_eq!(numbering.matches("<w:lvl ").count(), 8);
    }

    #[test]
    fn escapes_the_title() {
        let mut file = written("A & B <C>\u{1}", Lang::Ja);
        let core = part(&mut file, "docProps/core.xml");
        assert!(core.contains("<dc:title>A &amp; B &lt;C&gt;</dc:title>"));
    }

    #[test]
    fn sets_the_language_of_the_text() {
        for (lang, tag) in [(Lang::Ja, "ja-JP"), (Lang::En, "en-US")] {
            let styles = part(&mut written("t", lang), "word/styles.xml");
            assert!(styles.contains(&format!(r#"<w:lang w:val="{tag}""#)));
        }
    }

    #[test]
    fn starts_every_numbered_list_at_one() {
        let body = [1, 2, 3, 3].map(|id| format!(r#"<w:numId w:val="{id}"/>"#));
        let mut out = Cursor::new(Vec::new());
        write_docx(&body.concat(), "t", Lang::Ja, &mut out).unwrap();
        let mut file = zip::ZipArchive::new(out).unwrap();
        let numbering = part(&mut file, "word/numbering.xml");
        assert_eq!(numbering.matches("<w:num ").count(), 3);
        for id in [2, 3] {
            let start = format!(r#"<w:num w:numId="{id}"><w:abstractNumId w:val="2"/>"#);
            let (_, list) = numbering.split_once(&start).unwrap();
            let list = list.split("</w:num>").next().unwrap();
            assert_eq!(list.matches(r#"<w:startOverride w:val="1"/>"#).count(), 4);
        }
    }

    #[test]
    fn refuses_a_body_that_word_could_not_read() {
        for body in ["<w:p/></w:body >", "<w:sectPr/>", "\u{1}", "\u{FFFF}"] {
            let mut out = Cursor::new(Vec::new());
            assert!(write_docx(body, "t", Lang::Ja, &mut out).is_err());
            assert!(out.get_ref().is_empty());
        }
    }
}
