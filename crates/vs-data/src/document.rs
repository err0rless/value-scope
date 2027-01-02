//! The text of a filing, for the assistant.

use std::io::Read;
use vs_core::trf;

use crate::news::plain;

/// Where the management explains the figures. The first one is in the table of contents.
const HEART: &[&str] = &[
    "discussion and analysis of financial condition",
    "operating and financial review and prospects",
    "이사의 경영진단 및 분석의견",
    "사업의 내용",
];

/// Removes `<tag …>…</tag>` with everything inside, which isn't meant to be read.
pub fn without(text: &str, tag: &str) -> String {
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

/// Removes tags that only change how letters look. They may be in the middle of a word, where
/// other tags become spaces.
pub fn joined(text: &str) -> String {
    const LOOKS: &[&str] = &["span", "font", "b", "i", "u", "strong", "em"];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>').map(|n| n + start + 1) else {
            break;
        };
        let tag = rest[start + 1..end - 1].trim_start_matches('/');
        let mut words = tag.split(|c: char| !c.is_ascii_alphanumeric() && c != ':');
        let name = words.next().unwrap_or_default();
        let is_look = LOOKS.iter().any(|look| name.eq_ignore_ascii_case(look));
        out.push_str(&rest[..if is_look { start } else { end }]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn decoded(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        // Old Korean documents.
        Err(_) => encoding_rs::EUC_KR.decode(bytes).0.into_owned(),
    }
}

/// Whether the words at `at` are the title of a part: `Item 7. Management’s Discussion …` and
/// then a sentence. The table of contents goes on with a page, a mention with a quote or a dash.
fn is_title(lower: &str, at: usize, words: &str) -> bool {
    let before = lower[..at].trim_end();
    let before = before
        .strip_suffix("management’s")
        .or(before.strip_suffix("management's"))
        .unwrap_or(before);
    let before = before.trim_end().trim_end_matches(['.', ':']);
    let number = before.trim_end_matches(|c: char| c.is_ascii_digit());
    let after = &lower[at + words.len()..];
    let after = after
        .strip_prefix(" and results of operations")
        .unwrap_or(after);
    number.len() < before.len()
        && number.trim_end().ends_with("item")
        && (after.trim_start().starts_with(char::is_alphabetic)
            // `5.A Operating Results` in reports of foreign companies.
            || after.trim_start().starts_with("5.a"))
}

/// Whether a sentence begins behind a title without a number. In the middle of one it is only
/// a mention, and the reports of banks have many and no such title: they begin with what the
/// management has to say.
fn begins(text: &str, end: usize) -> bool {
    let after = &text[end..];
    let more = " and results of operations";
    let has_more = after
        .get(..more.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(more));
    let after = if has_more {
        &after[more.len()..]
    } else {
        after
    };
    after.trim_start().starts_with(char::is_uppercase)
}

/// The start of a long text and the part that explains the figures, with at most about so many
/// letters. An annual report may have a million.
fn shortened(text: &str, most: usize) -> String {
    let count = text.chars().count();
    if count <= most {
        return text.to_owned();
    }
    // What a report starts with: the company, the period, its business or a summary.
    let begin = most / 4;
    let lower = text.to_ascii_lowercase();
    let heart = HEART.iter().find_map(|words| {
        let places = lower.match_indices(words).map(|(at, _)| at);
        // Later titles are mentions without quotes.
        let title = places.clone().find(|at| is_title(&lower, *at, words));
        // Otherwise the last one that still has a good part of the text behind it.
        title.or_else(|| {
            places
                .filter(|at| *at > begin && *at < text.len() * 9 / 10)
                .filter(|at| !words.is_ascii() || begins(text, at + words.len()))
                .last()
        })
    });
    let take = |text: &str, n| text.chars().take(n).collect::<String>();
    match heart {
        Some(at) => trf!(
            "{}\n[중략]\n{}\n[이하 생략]",
            "{}\n[part left out]\n{}\n[rest left out]",
            take(text, begin),
            take(&text[at..], most - begin)
        ),
        None => trf!("{}\n[이하 생략]", "{}\n[rest left out]", take(text, most)),
    }
}

pub fn read_page(bytes: &[u8], most: usize) -> Option<String> {
    let mut text = decoded(bytes);
    // `ix:header` holds figures for machines in reports to the SEC.
    for tag in ["style", "script", "ix:header"] {
        text = without(&text, tag);
    }
    let text = plain(&joined(&text));
    (!text.is_empty()).then(|| shortened(&text, most))
}

/// OpenDART packs documents. The first file is the filing, the others are attachments.
pub fn read_archive(bytes: &[u8], most: usize) -> Option<String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut page = Vec::new();
    let file = archive.by_index(0).ok()?;
    file.take(60 << 20).read_to_end(&mut page).ok()?;
    read_page(&page, most)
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

/// The pages of a filing that are long enough for a table of figures, those first that sound
/// like one.
pub fn pages(index: &[u8]) -> Vec<String> {
    const SIZES: std::ops::Range<usize> = 20_000..8_000_000;
    let index: serde_json::Value = serde_json::from_slice(index).unwrap_or_default();
    let files = index["directory"]["item"].as_array();
    let page = |file: &serde_json::Value| {
        let name = file["name"].as_str()?;
        let size: usize = file["size"].as_str()?.parse().ok()?;
        let lower = name.to_ascii_lowercase();
        let is_plain = lower
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
        // The SEC makes `R2.htm` and the index itself.
        let is_made = lower.contains("-index")
            || lower
                .strip_prefix('r')
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
        let is_page = lower.ends_with(".htm") && is_plain && !is_made;
        let sounds = [
            "financ", "result", "earn", "report", "ex99", "ex-99", "guidance",
        ]
        .iter()
        .any(|word| lower.contains(word));
        (is_page && SIZES.contains(&size)).then(|| (!sounds, name.to_owned()))
    };
    let mut pages: Vec<_> = files.into_iter().flatten().filter_map(page).collect();
    pages.sort_by_key(|(rank, _)| *rank);
    pages.into_iter().map(|(_, name)| name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGEST: usize = 180_000;

    #[test]
    fn only_what_people_read_is_left() {
        let page = "<html><STYLE>p { color: red }</STYLE><ix:header><a>123</a></ix:header>\
                    <p>Revenue&nbsp;was <b>$5</b></p><script>x()</script></html>";
        assert_eq!(
            read_page(page.as_bytes(), LONGEST).unwrap(),
            "Revenue was $5"
        );
        let split = "<td><b>FINAN</b><SPAN style='x'>CIAL</SPAN></td><td>1</td><br/>a < b";
        assert_eq!(
            read_page(split.as_bytes(), LONGEST).unwrap(),
            "FINANCIAL 1 a < b"
        );
        let (old, _, _) = encoding_rs::EUC_KR.encode("<p>유상증자 결정</p>");
        assert_eq!(read_page(&old, LONGEST).unwrap(), "유상증자 결정");
        assert_eq!(read_page(b"<p></p>", LONGEST), None);
    }

    #[test]
    fn long_reports_keep_the_explanation_of_the_management() {
        let heart = "Management's Discussion and Analysis of Financial Condition";
        let filler = "word ".repeat(60_000);
        let text = format!("Cover {heart} 30 {filler} {heart} Sales rose. {filler}");
        let short = shortened(&text, LONGEST);
        assert!(short.chars().count() < LONGEST + 100);
        assert!(short.starts_with("Cover"));
        assert!(short.contains("Sales rose."));
    }

    #[test]
    fn mentions_are_not_mistaken_for_the_explanation() {
        let title =
            "Management’s Discussion and Analysis of Financial Condition and Results of Operations";
        let filler = "word ".repeat(20_000);
        let text = format!(
            "Item 2. {title} 28 {filler} see “{title}” {filler} ITEM 2. {title} Sales rose. {filler} \
             as defined in Item 7. {title}—Overview {filler} refer to Part II, Item 7. {title} in our report"
        );
        assert!(shortened(&text, LONGEST).contains("Sales rose."));
        let title = "Operating and Financial Review and Prospects";
        let text = format!(
            "Item 5. {title} 72 {filler} {filler} ITEM 5. {title} 5.A Results Sales rose. {filler} \
             see “Item 5. {title} — 5.A Results”"
        );
        assert!(shortened(&text, LONGEST).contains("Sales rose."));
    }

    #[test]
    fn a_report_that_begins_with_the_explanation_is_kept_from_the_start() {
        let filler = "word ".repeat(60_000);
        let text = format!(
            "Executive Summary Profits rose. {filler} statements in Management’s Discussion and \
             Analysis of Financial Condition and Results of Operations, are “forward-looking” {filler}"
        );
        let short = shortened(&text, LONGEST);
        assert!(short.starts_with("Executive Summary Profits rose."));
        assert!(!short.contains("[중략]"));
        let korean = format!("표지 {filler} IV. 이사의 경영진단 및 분석의견 매출 증가 {filler}");
        assert!(shortened(&korean, LONGEST).contains("매출 증가"));
    }

    /// Shows what is kept of the pages of `real_reports`:
    /// `VS_PAGES=dir cargo test -p vs-data reports_look -- --ignored --nocapture`
    #[test]
    #[ignore = "needs downloaded pages"]
    fn reports_look() {
        let pages = std::fs::read_dir(std::env::var("VS_PAGES").unwrap()).unwrap();
        for path in pages.map(|page| page.unwrap().path()) {
            let text = read_page(&std::fs::read(&path).unwrap(), LONGEST).unwrap();
            let heart = text.split_once("[중략]\n").map(|(_, heart)| heart);
            let heart = heart.map(|heart| heart.chars().take(150).collect::<String>());
            println!("{:?} {} {heart:?}", path.file_name().unwrap(), text.len());
        }
    }

    #[test]
    fn the_press_release_is_found() {
        let index = br#"{"directory":{"item":[{"name":"a8k.htm"},{"name":"../ex99.htm"},{"name":"a-ex991.htm"}]}}"#;
        assert_eq!(press_release(index).as_deref(), Some("a-ex991.htm"));
    }

    #[test]
    fn only_pages_with_room_for_figures_are_read() {
        let index = br#"{"directory":{"item":[
            {"name":"0001-26-1-index.htm","size":"90000"}, {"name":"R2.htm","size":"90000"},
            {"name":"6k.htm","size":"9000"}, {"name":"slides.htm","size":"40000"},
            {"name":"financial-statements.htm","size":"28110"}, {"name":"book.htm","size":"90000000"},
            {"name":"../results.htm","size":"40000"}, {"name":"logo.jpg","size":"40000"}
        ]}}"#;
        assert_eq!(pages(index), ["financial-statements.htm", "slides.htm"]);
        assert!(pages(b"not json").is_empty());
    }
}
