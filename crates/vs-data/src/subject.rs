//! What an article is about: everything, a field of business or a company.

use vs_core::{Scope, Sector, Theme};

/// Words in a title that name a field. They don't name anything else: `조선` is a newspaper, too,
/// and `은행` a part of the central bank.
const SECTORS: &[(Sector, &[&str])] = &[
    (
        Sector::Chips,
        &[
            "반도체",
            "HBM",
            "D램",
            "낸드",
            "파운드리",
            "웨이퍼",
            "TSMC",
            "DRAM",
        ],
    ),
    (
        Sector::Software,
        &[
            "AI",
            "인공지능",
            "클라우드",
            "데이터센터",
            "소프트웨어",
            "챗GPT",
            "빅테크",
        ],
    ),
    (
        Sector::Cars,
        &[
            "자동차",
            "완성차",
            "전기차",
            "자율주행",
            "로보택시",
            "수입차",
            "車",
        ],
    ),
    (
        Sector::Batteries,
        &[
            "배터리",
            "2차전지",
            "이차전지",
            "양극재",
            "음극재",
            "리튬",
            "전고체",
        ],
    ),
    (
        Sector::Energy,
        &[
            "원전",
            "SMR",
            "태양광",
            "풍력",
            "정유",
            "석유화학",
            "LNG",
            "전력망",
            "전력기기",
            "재생에너지",
        ],
    ),
    (
        Sector::Health,
        &[
            "바이오",
            "제약",
            "신약",
            "임상",
            "FDA",
            "비만약",
            "비만치료제",
            "의료기기",
            "치료제",
        ],
    ),
    (
        Sector::Finance,
        &[
            "시중은행",
            "은행권",
            "은행주",
            "저축은행",
            "인터넷은행",
            "금융지주",
            "금융권",
            "증권사",
            "증권업",
            "보험사",
            "보험업",
            "카드사",
        ],
    ),
    (
        Sector::Defense,
        &[
            "방산",
            "방위산업",
            "조선업",
            "조선사",
            "조선소",
            "조선산업",
            "K조선",
            "K-조선",
            "잠수함",
            "우주항공",
            "항공우주",
            "발사체",
        ],
    ),
    (
        Sector::Crypto,
        &[
            "비트코인",
            "이더리움",
            "가상자산",
            "가상화폐",
            "암호화폐",
            "스테이블코인",
        ],
    ),
    (
        Sector::Consumer,
        &[
            "화장품",
            "K뷰티",
            "K-뷰티",
            "백화점",
            "면세점",
            "대형마트",
            "이커머스",
            "유통업",
            "식품업",
            "K푸드",
            "K-푸드",
        ],
    ),
    (
        Sector::Property,
        &[
            "부동산",
            "아파트",
            "건설사",
            "건설업",
            "재건축",
            "재개발",
            "집값",
            "주택",
        ],
    ),
];

/// What to ask a search for to get articles about a field. Together with words that matter to
/// somebody who owns stocks.
pub fn query(sector: Sector) -> String {
    let names = match sector {
        Sector::Chips => "반도체 OR HBM",
        Sector::Software => "AI OR 데이터센터",
        Sector::Cars => "자동차 OR 전기차",
        Sector::Batteries => "배터리 OR 2차전지",
        Sector::Energy => "원전 OR 정유 OR 태양광",
        Sector::Health => "제약 OR 바이오 OR 신약",
        Sector::Finance => "금융지주 OR 증권사 OR 은행권",
        Sector::Defense => "방산 OR 조선업",
        Sector::Crypto => "비트코인 OR 가상자산",
        Sector::Consumer => "화장품 OR 면세점 OR 백화점",
        Sector::Property => "건설사 OR 부동산 OR 아파트",
    };
    format!("({names}) (주가 OR 실적 OR 수주 OR 수출 OR 관세 OR 급등 OR 급락) when:1d")
}

/// Whether a word is in a text. One in Latin letters isn't a part of another one there.
fn has(text: &str, word: &str) -> bool {
    if !word.is_ascii() {
        return text.contains(word);
    }
    text.match_indices(word).any(|(at, _)| {
        let is_latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphabetic());
        !is_latin(text[..at].chars().next_back())
            && !is_latin(text[at + word.len()..].chars().next())
    })
}

/// The fields that a title names, in their usual order.
pub fn sectors(title: &str) -> Vec<Sector> {
    let named = SECTORS
        .iter()
        .filter(|(_, words)| words.iter().any(|word| has(title, word)));
    named.map(|(sector, _)| *sector).collect()
}

/// What a reason from the words about the economy belongs to.
pub fn theme(reason: &str) -> Option<Theme> {
    Some(match reason {
        "기준금리" | "미 연준" | "금통위" | "국채 금리" => Theme::Rates,
        "물가" | "경기침체" | "경제성장률" | "고용" | "금융위기" | "가계부채" => {
            Theme::Growth
        }
        "환율" => Theme::Currency,
        "미국 증시" => Theme::America,
        "국내 증시" | "거래 일시 중단" | "증시 제도" => Theme::Korea,
        "무역" | "수출" => Theme::Trade,
        "유가" => Theme::Materials,
        _ => return None,
    })
}

/// The words in brackets at the start, and what follows them.
fn headed(title: &str) -> (&str, &str) {
    let mut rest = title.trim_start();
    while let Some(inner) = rest.strip_prefix('[')
        && let Some((_, after)) = inner.split_once(']')
    {
        rest = after.trim_start();
    }
    let head = &title[..title.len() - rest.len()];
    let quotes = ['"', '\'', '“', '‘', '<', '「'];
    (head, rest.trim_start_matches(quotes))
}

/// The one thing that a title is about. `words` are its words about the economy, the strongest
/// first, and `companies` the names in it.
pub fn scope(
    title: &str,
    words: &[(i32, &'static str)],
    sectors: &[Sector],
    companies: &[&str],
) -> Scope {
    /// Interest rates, prices and crises, which are about everything whoever is named with them.
    const STRONG: i32 = 26;
    let is_market = |text: &str| {
        let words = ["증시", "코스피", "코스닥", "나스닥", "환율", "마감시황"];
        words.iter().any(|word| text.contains(word))
    };
    let (head, rest) = headed(title);
    if is_market(head) {
        return Scope::Market;
    }
    if companies.iter().any(|name| rest.starts_with(name)) {
        return Scope::Company;
    }
    // It has its own news all day, and each names a reason from the economy.
    if sectors.contains(&Sector::Crypto) && !is_market(rest) {
        return Scope::Sector;
    }
    let is_strong = words.first().is_some_and(|(points, _)| *points >= STRONG);
    if is_strong || is_market(rest) {
        return Scope::Market;
    }
    match (companies, sectors) {
        ([_, ..], _) => Scope::Company,
        ([], [_, ..]) => Scope::Sector,
        ([], []) => Scope::Market,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_other_words_dont_count() {
        assert_eq!(
            sectors("AI가 바꾸는 반도체"),
            [Sector::Chips, Sector::Software]
        );
        assert!(sectors("PARIS FAIR, 조선일보·한국은행").is_empty());
    }

    #[test]
    fn everything_is_about_one_thing() {
        let of = |title, points, companies: &[&str]| {
            scope(title, &[(points, "")], &sectors(title), companies)
        };
        let nvidia = &["엔비디아"][..];
        let company = of("엔비디아, 나스닥 하락에도 급등", 18, nvidia);
        assert_eq!(company, Scope::Company);
        let wrap = of("[뉴욕증시] 엔비디아 28%↓, 나흘째 하락", 18, nvidia);
        assert_eq!(wrap, Scope::Market);
        let wrap = of("뉴욕증시, 나흘 연속 하락…엔비디아 급락", 18, nvidia);
        assert_eq!(wrap, Scope::Market);
        assert_eq!(of("12월 반도체 수출 첫 700억 달러", 14, &[]), Scope::Sector);
        assert_eq!(
            of("[단독] \"엔비디아 투자\" 확대", 0, nvidia),
            Scope::Company
        );
        assert_eq!(of("연준 금리 인상에 반도체 울상", 34, &[]), Scope::Market);
        assert_eq!(of("미국 관세 협상 재개", 22, &[]), Scope::Market);
        assert_eq!(of("연준 금리 인상에 비트코인 급락", 34, &[]), Scope::Sector);
    }
}
