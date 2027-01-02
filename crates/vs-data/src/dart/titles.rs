//! Titles of Korean filings in English. They are always written in the same way, so they can be
//! looked up. One that isn't here stays as it is: a guess could say the opposite.

use vs_core::{find_name, names};

/// Without spaces, and with the same dot everywhere.
const TITLES: &[(&str, &str)] = names!(filings);

/// What stands behind a title in brackets.
const NOTES: &[(&str, &str)] = names!(filing_notes);

/// What stands before it: `[기재정정]`.
const MARKS: &[(&str, &str)] = names!(filing_marks);

/// `2026.09` is `Sep 2026`.
fn month(text: &str) -> Option<String> {
    let first = chrono::NaiveDate::parse_from_str(&format!("{text}.01"), "%Y.%m.%d").ok()?;
    Some(first.format("%b %Y").to_string())
}

/// The last brackets and what is before them.
fn last_note(text: &str) -> Option<(&str, &str)> {
    let inner = text.strip_suffix(')')?;
    let mut depth = 0;
    for (at, c) in inner.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' if depth == 0 => return Some((&text[..at], &inner[at + 1..])),
            '(' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `None` if any part of it isn't known.
pub fn english(title: &str) -> Option<String> {
    let text: String = title.split_whitespace().collect();
    let text = text.replace(['ㆍ', '・', '‧', 'ᆞ'], "·");
    let (mut rest, mut marks) = (text.as_str(), String::new());
    while let Some((mark, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        marks.push_str(&format!("[{}] ", find_name(MARKS, mark)?));
        rest = after;
    }
    let mut notes: Vec<String> = Vec::new();
    loop {
        if let Some(name) = find_name(TITLES, rest) {
            let notes: String = notes.iter().rev().map(|n| format!(" ({n})")).collect();
            return Some(format!("{marks}{name}{notes}"));
        }
        let (before, note) = last_note(rest)?;
        if before == "주요사항보고서" {
            rest = note;
            continue;
        }
        notes.push(month(note).or_else(|| find_name(NOTES, note).map(Into::into))?);
        rest = before;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_told_in_english() {
        for (title, told) in [
            ("분기보고서 (2026.09)", "Quarterly report (Sep 2026)"),
            (
                "[기재정정]주요사항보고서(유상증자결정)",
                "[Corrected] Decision to issue new shares",
            ),
            (
                "연결재무제표기준영업(잠정)실적(공정공시)",
                "Preliminary consolidated results (fair disclosure)",
            ),
            (
                "임원ㆍ주요주주특정증권등소유상황보고서",
                "Insider ownership report",
            ),
            (
                "매출액또는손익구조30%(대규모법인은15%)이상변경(자회사의 주요경영사항)",
                "Large change in revenue or profit (subsidiary)",
            ),
            (
                "조회공시요구(풍문또는보도)에대한답변(미확정)",
                "Answer to exchange about rumors or reports (undecided)",
            ),
            ("현금ㆍ현물배당 결정", "Dividend declared"),
        ] {
            assert_eq!(english(title).as_deref(), Some(told));
        }
    }

    #[test]
    fn an_unknown_part_is_no_reason_to_guess() {
        assert_eq!(english("상장폐지사유해소"), None);
        assert_eq!(english("기타경영사항(자율공시)(신제품 출시)"), None);
        assert_eq!(english("[새표시]사업보고서"), None);
    }
}
