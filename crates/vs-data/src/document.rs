//! The text of a filing, for the assistant.

use std::io::Read;

use crate::news::plain;

/// About 30,000 words of English. A whole annual report would be five times that.
const LONGEST: usize = 180_000;
/// What a report starts with: the company, the period and a summary.
const START: usize = 30_000;

/// Where the management explains the figures. The first one is in the table of contents.
const HEART: &[&str] = &[
    "discussion and analysis of financial condition",
    "이사의 경영진단 및 분석의견",
    "사업의 내용",
];

/// Removes `<tag …>…</tag>` with everything inside, which isn't meant to be read.
fn without(text: &str, tag: &str) -> String {
    // Lowercase letters of ASCII have the same length, so positions fit both.
    let lower = text.to_ascii_lowercase();
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(start) = lower[at..].find(&open).map(|n| n + at) {
        out.push_str(&text[at..start]);
        match lower[start..].find(&close) {
            Some(end) => at = start + end + close.len(),
            None => return out,
        }
    }
    out.push_str(&text[at..]);
    out
}

fn decoded(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        // Old Korean documents.
        Err(_) => encoding_rs::EUC_KR.decode(bytes).0.into_owned(),
    }
}

/// The start of a long text and the part that explains the figures.
fn shortened(text: &str) -> String {
    let count = text.chars().count();
    if count <= LONGEST {
        return text.to_owned();
    }
    let lower = text.to_ascii_lowercase();
    let heart = HEART.iter().find_map(|words| {
        // The last one that still has a good part of the text behind it.
        let places = lower.match_indices(words).map(|(at, _)| at);
        places
            .filter(|at| *at > START && *at < text.len() * 9 / 10)
            .last()
    });
    let take = |text: &str, n| text.chars().take(n).collect::<String>();
    match heart {
        Some(at) => format!(
            "{}\n[중략]\n{}\n[이하 생략]",
            take(text, START),
            take(&text[at..], LONGEST - START)
        ),
        None => format!("{}\n[이하 생략]", take(text, LONGEST)),
    }
}

pub fn read_page(bytes: &[u8]) -> Option<String> {
    let mut text = decoded(bytes);
    // `ix:header` holds figures for machines in reports to the SEC.
    for tag in ["style", "script", "ix:header"] {
        text = without(&text, tag);
    }
    let text = plain(&text);
    (!text.is_empty()).then(|| shortened(&text))
}

/// OpenDART packs documents. The first file is the filing, the others are attachments.
pub fn read_archive(bytes: &[u8]) -> Option<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut page = Vec::new();
    let file = archive.by_index(0).ok()?;
    file.take(60 << 20).read_to_end(&mut page).ok()?;
    read_page(&page)
}

/// The press release that comes with an announcement. The page itself often only names it.
pub fn press_release(index: &[u8]) -> Option<String> {
    let index: serde_json::Value = serde_json::from_slice(index).ok()?;
    let files = index["directory"]["item"].as_array()?;
    let names = files.iter().filter_map(|file| file["name"].as_str());
    let is_release = |name: &&str| {
        let lower = name.to_ascii_lowercase();
        let is_page = lower.ends_with(".htm") || lower.ends_with(".html");
        let is_plain = name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
        is_page
            && is_plain
            && (lower.contains("ex99") || lower.contains("ex-99") || lower.contains("991"))
    };
    names.into_iter().find(is_release).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_people_read_is_left() {
        let page = "<html><STYLE>p { color: red }</STYLE><ix:header><a>123</a></ix:header>\
                    <p>Revenue&nbsp;was <b>$5</b></p><script>x()</script></html>";
        assert_eq!(read_page(page.as_bytes()).unwrap(), "Revenue was $5");
        let (old, _, _) = encoding_rs::EUC_KR.encode("<p>유상증자 결정</p>");
        assert_eq!(read_page(&old).unwrap(), "유상증자 결정");
        assert_eq!(read_page(b"<p></p>"), None);
    }

    #[test]
    fn long_reports_keep_the_explanation_of_the_management() {
        let heart = "Management's Discussion and Analysis of Financial Condition";
        let filler = "word ".repeat(60_000);
        let text = format!("Cover {heart} 30 {filler} {heart} Sales rose. {filler}");
        let short = shortened(&text);
        assert!(short.chars().count() < LONGEST + 100);
        assert!(short.starts_with("Cover"));
        assert!(short.contains("Sales rose."));
    }

    #[test]
    fn the_press_release_is_found() {
        let index = br#"{"directory":{"item":[{"name":"a8k.htm"},{"name":"../ex99.htm"},{"name":"a-ex991.htm"}]}}"#;
        assert_eq!(press_release(index).as_deref(), Some("a-ex991.htm"));
    }
}
