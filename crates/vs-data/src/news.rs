//! News from the feeds of publishers, and how much each article matters.
//!
//! Only titles and short summaries with a link to the publisher, for the user alone.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, FixedOffset};
use quick_xml::events::Event;
use vs_core::{
    News, Origin, Phrase, Scope, Sector, Symbol, Theme, Time, Topic, is_english, phrase, tr, trf,
};

use crate::english;
use crate::http::encoded;
use crate::subject;

/// A feed about the whole economy.
pub struct Feed {
    pub publisher: Phrase,
    pub url: &'static str,
    /// Of the institution that decides, not about it.
    pub is_official: bool,
}

const fn feed(publisher: Phrase, url: &'static str, is_official: bool) -> Feed {
    Feed {
        publisher,
        url,
        is_official,
    }
}

const ANALYSIS: Phrase = phrase("미국 상무부 경제분석국", "US BEA");
const RESERVE: Phrase = phrase("미국 연방준비제도", "Federal Reserve");
const BANK_OF_KOREA: Phrase = phrase("한국은행", "Bank of Korea");

pub fn feeds() -> &'static [Feed] {
    if is_english() {
        FEEDS_IN_ENGLISH
    } else {
        FEEDS
    }
}

const FEEDS_IN_ENGLISH: &[Feed] = &[
    feed(
        phrase("연합뉴스", "Yonhap News"),
        "https://en.yna.co.kr/RSS/news.xml",
        false,
    ),
    feed(
        phrase("코리아헤럴드", "The Korea Herald"),
        "https://www.koreaherald.com/rss/kh_Business",
        false,
    ),
    feed(ANALYSIS, "https://apps.bea.gov/rss/rss.xml", true),
    feed(
        RESERVE,
        "https://www.federalreserve.gov/feeds/press_all.xml",
        true,
    ),
    feed(
        BANK_OF_KOREA,
        "https://www.bok.or.kr/eng/bbs/E0000634/news.rss?menuNo=400069",
        true,
    ),
];

const FEEDS: &[Feed] = &[
    feed(
        phrase("연합뉴스", "Yonhap News"),
        "https://www.yna.co.kr/rss/economy.xml",
        false,
    ),
    feed(
        phrase("한국경제", "Hankyung"),
        "https://www.hankyung.com/feed/finance",
        false,
    ),
    feed(
        phrase("한국경제", "Hankyung"),
        "https://www.hankyung.com/feed/economy",
        false,
    ),
    feed(
        phrase("매일경제", "Maeil Business"),
        "https://www.mk.co.kr/rss/50200011/",
        false,
    ),
    feed(
        phrase("매일경제", "Maeil Business"),
        "https://www.mk.co.kr/rss/30100041/",
        false,
    ),
    feed(
        phrase("한국경제", "Hankyung"),
        "https://www.hankyung.com/feed/international",
        false,
    ),
    feed(
        phrase("연합뉴스", "Yonhap News"),
        "https://www.yna.co.kr/rss/market.xml",
        false,
    ),
    feed(
        phrase("매일경제", "Maeil Business"),
        "https://www.mk.co.kr/rss/30300018/",
        false,
    ),
    feed(ANALYSIS, "https://apps.bea.gov/rss/rss.xml", true),
    feed(
        RESERVE,
        "https://www.federalreserve.gov/feeds/press_all.xml",
        true,
    ),
    feed(
        BANK_OF_KOREA,
        "https://www.bok.or.kr/portal/bbs/P0000559/news.rss?menuNo=200690",
        true,
    ),
];

/// The newest articles that name a stock. Sends its name to Google.
pub fn search(name: &str) -> String {
    if is_english() {
        return searched(&english::query(name));
    }
    searched(&format!("\"{name}\" when:2d"))
}

/// The newest articles about a field that somebody who owns stocks wants to know of.
pub fn search_sector(sector: Sector) -> String {
    searched(&subject::query(sector))
}

/// The newest articles about a part of the economy. Only in English, as there are feeds about all
/// of it in Korean.
pub fn search_theme(theme: Theme) -> Option<String> {
    is_english().then(|| searched(&english::query_of_theme(theme)))
}

fn searched(query: &str) -> String {
    let query = encoded(query);
    let edition = match is_english() {
        true => "hl=en-US&gl=US&ceid=US:en",
        false => "hl=ko&gl=KR&ceid=KR:ko",
    };
    format!("https://news.google.com/rss/search?q={query}&{edition}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Article {
    pub title: String,
    pub publisher: String,
    pub url: String,
    pub summary: Option<String>,
    pub at: Option<Time>,
    pub is_official: bool,
}

/// Text without tags. Some feeds escape it twice.
pub fn plain(text: &str) -> String {
    let text = unescaped(&unescaped(text));
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag = &rest[start + 1..];
        // `A < B` isn't a tag.
        let is_tag = tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        match tag.find('>') {
            Some(end) if is_tag => {
                out.push(' ');
                rest = &tag[end + 1..];
            }
            _ => {
                out.push('<');
                rest = tag;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let code = match code.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => code.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "hellip" => '…',
        "middot" => '·',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "ndash" => '–',
        "mdash" => '—',
        _ => return None,
    })
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.bytes().take(12).position(|b| b == b';');
        match end.and_then(|end| Some((entity(&rest[1..end])?, end))) {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn time(text: &str) -> Option<Time> {
    let text = text.trim();
    let korean = FixedOffset::east_opt(9 * 3600)?;
    DateTime::parse_from_rfc2822(text)
        // `+09:00` in place of `+0900`.
        .or_else(|_| DateTime::parse_from_str(text, "%a, %d %b %Y %H:%M:%S %:z"))
        .or_else(|_| DateTime::parse_from_rfc3339(text))
        .ok()
        .map(|at| at.with_timezone(&korean))
}

/// Not news, whatever it says.
const NOISE: &[&str] = &[
    "이 시각 헤드라인",
    "[표]",
    "[인사]",
    "신년사",
    "[기고]",
    "[사설]",
    "[칼럼]",
    "[부고]",
    "[포토]",
    "[사진]",
    "[게시판]",
    "[운세]",
    "오늘의 운세",
    "[광고]",
];

/// Reads an RSS feed. Articles without an address on the web are left out, as the address
/// is opened by the browser.
pub fn read(bytes: &[u8], publisher: &str, is_official: bool) -> Vec<Article> {
    let text = String::from_utf8_lossy(bytes);
    let mut reader = quick_xml::Reader::from_str(&text);
    reader.config_mut().check_end_names = false;
    let mut articles = Vec::new();
    let mut fields: Option<HashMap<Vec<u8>, String>> = None;
    let mut tag = Vec::new();
    // A feed that breaks off still has the articles before.
    while let Ok(event) = reader.read_event() {
        let piece = match event {
            Event::Start(start) => {
                tag = start.name().as_ref().to_vec();
                if tag == b"item" {
                    fields = Some(HashMap::new());
                }
                continue;
            }
            Event::End(end) => {
                tag.clear();
                if end.name().as_ref() == b"item"
                    && let Some(fields) = fields.take()
                {
                    articles.extend(article(&fields, publisher, is_official));
                }
                continue;
            }
            Event::Eof => break,
            Event::Text(text) => text.decode().map(String::from).unwrap_or_default(),
            Event::CData(text) => text.decode().map(String::from).unwrap_or_default(),
            Event::GeneralRef(name) => format!("&{};", name.decode().unwrap_or_default()),
            _ => continue,
        };
        if let Some(fields) = &mut fields
            && !tag.is_empty()
        {
            fields.entry(tag.clone()).or_default().push_str(&piece);
        }
    }
    articles
}

fn article(
    fields: &HashMap<Vec<u8>, String>,
    publisher: &str,
    is_official: bool,
) -> Option<Article> {
    let field = |name: &str| fields.get(name.as_bytes()).map(String::as_str);
    let mut title = plain(field("title")?);
    let url = unescaped(field("link")?).trim().to_owned();
    let is_web = url.starts_with("https://") || url.starts_with("http://");
    if !is_web || title.is_empty() || NOISE.iter().any(|noise| title.contains(noise)) {
        return None;
    }
    let source = field("source").map(plain).filter(|s| !s.is_empty());
    let is_search = source.is_some();
    let publisher = source.unwrap_or_else(|| publisher.to_owned());
    if let Some(bare) = title.strip_suffix(&format!(" - {publisher}")) {
        title = bare.trim().to_owned();
    }
    let mut publisher = publisher;
    if is_english() {
        if english::is_noise(&title) {
            return None;
        }
        if let Some(name) = english::publisher(&publisher) {
            publisher = name.into();
        }
    }
    // Searches only repeat the title there.
    let summary = field("description").filter(|_| !is_search).map(plain);
    let summary = summary.filter(|s| !s.is_empty() && *s != title).map(|s| {
        let mut short: String = s.chars().take(160).collect();
        if short.len() < s.len() {
            short.push('…');
        }
        short
    });
    Some(Article {
        title,
        publisher,
        url,
        summary,
        at: field("pubDate").and_then(time),
        is_official,
    })
}

/// A stock that news are collected for.
#[derive(Clone, Debug, PartialEq)]
pub struct Interest {
    pub symbol: Symbol,
    pub name: String,
    pub topic: Option<Topic>,
}

/// What to search for. News speak of the company, not of its preferred shares or class.
pub fn company(symbol: &Symbol, name: &str) -> String {
    let name = name.trim();
    if is_english() {
        return english::company(name);
    }
    if symbol.country() == vs_core::Country::Us {
        // `ASML 홀딩(ADR)` is `ASML` to everyone else.
        let name = name.split_once('(').map_or(name, |(name, _)| name).trim();
        let bare = name.rsplit_once(' ').filter(|(bare, last)| match *last {
            "A" | "B" | "C" => true,
            "홀딩" | "홀딩스" => bare.chars().count() > 2,
            _ => false,
        });
        return bare.map_or(name, |(bare, _)| bare).to_owned();
    }
    // Ordinary shares end with 0.
    if !symbol.as_str().ends_with('0') {
        let bare = name
            .trim_end_matches('B')
            .trim_end_matches(|c: char| c.is_ascii_digit());
        if let Some(bare) = bare.strip_suffix('우') {
            return bare
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .to_owned();
        }
    }
    name.to_owned()
}

const PARTICLES: &[&str] = &[
    "은", "는", "이", "가", "을", "를", "의", "도", "와", "과", "에", "로", "으로", "에서", "에게",
    "만", "까지", "부터", "보다", "측", "주", "주가", "주식", "發", "株",
];

/// Whether a text names a company. `LG전자` doesn't name `LG`.
pub fn names(text: &str, name: &str) -> bool {
    if is_english() {
        return english::name_place(text, name).is_some();
    }
    if name.chars().count() < 2 {
        return false;
    }
    let (text, name) = (text.to_lowercase(), name.to_lowercase());
    text.match_indices(&name).any(|(at, _)| {
        let is_start = !text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        let after = &text[at + name.len()..];
        let word: String = after.chars().take_while(|c| c.is_alphanumeric()).collect();
        // `삼성전자 3분기` and `삼성전자에서`.
        is_start && (word.is_empty() || PARTICLES.contains(&word.as_str()))
    })
}

/// Words that make an article matter: the words in Korean and in English, the points and what to
/// show as the reason. Those in English are compared by [`english::place`].
type Words = &'static [(
    &'static [&'static str],
    &'static [&'static str],
    i32,
    Phrase,
)];

pub const ECONOMY: Words = &[
    (
        &[
            "기준금리",
            "금리 인상",
            "금리 인하",
            "금리 동결",
            "금리인상",
            "금리인하",
        ],
        &[
            "interest rate",
            "rate cut",
            "rate hike",
            "rate increase",
            "policy rate",
            "base rate",
            "rate decision",
            "cuts rates",
            "cut rates",
            "hikes rates",
            "raises rates",
            "holds rates",
            "mortgage rate",
        ],
        34,
        phrase("기준금리", "Interest rates"),
    ),
    (
        &["FOMC", "연준", "Federal Open Market Committee", "연방준비"],
        &[
            "Fed",
            "Federal Reserve",
            "FOMC",
            "Federal Open Market Committee",
        ],
        30,
        phrase("미 연준", "Federal Reserve"),
    ),
    (
        &["금통위", "금융통화위원회", "통화정책방향", "통화신용정책"],
        &["Bank of Korea", "BOK", "Monetary Policy Decision"],
        30,
        phrase("금통위", "Bank of Korea"),
    ),
    (
        &[
            "소비자물가",
            "CPI",
            "PCE",
            "Personal Income and Outlays",
            "인플레이션",
            "생산자물가",
        ],
        &[
            "inflation",
            "CPI",
            "PCE",
            "PPI",
            "consumer price",
            "producer price",
            "Producer Price Index",
            "Personal Income and Outlays",
        ],
        26,
        phrase("물가", "Inflation"),
    ),
    (
        &["금융위기", "디폴트", "모라토리엄", "구제금융"],
        &[
            "financial crisis",
            "debt crisis",
            "debt default",
            "moratorium",
            "bailout",
            "bank run",
        ],
        34,
        phrase("금융위기", "Financial crisis"),
    ),
    (
        &["경기침체", "경기 침체", "리세션"],
        &["recession", "stagflation", "economic downturn"],
        24,
        phrase("경기침체", "Recession"),
    ),
    (
        &["관세", "무역협상", "수출통제", "수출 통제"],
        &[
            "tariff",
            "trade negotiation",
            "trade agreement",
            "trade pact",
            "trade war",
            "import duty",
            "export control",
            "export curb",
        ],
        22,
        phrase("무역", "Trade"),
    ),
    (
        &["환율", "원/달러", "원달러", "달러화", "엔화"],
        &[
            "exchange rate",
            "forex",
            "dollar index",
            "US dollar",
            "U.S. dollar",
            "dollar falls",
            "dollar rises",
            "dollar slips",
            "dollar gains",
            "dollar weakens",
            "dollar strengthens",
            "Korean won",
            "won weakens",
            "won strengthens",
            "yen",
            "USD/JPY",
            "USD/KRW",
        ],
        20,
        phrase("환율", "Exchange rates"),
    ),
    (
        &["GDP", "Gross Domestic Product", "경제성장률", "성장률"],
        &[
            "GDP",
            "Gross Domestic Product",
            "economic growth",
            "Gross National Income",
        ],
        20,
        phrase("경제성장률", "Economic growth"),
    ),
    (
        &["비농업", "실업률", "고용지표", "고용보고서"],
        &[
            "jobs report",
            "payroll",
            "unemployment",
            "jobless claims",
            "jobless rate",
        ],
        20,
        phrase("고용", "Jobs"),
    ),
    (
        &["국채", "장단기 금리", "채권금리"],
        &[
            "Treasury yield",
            "bond yield",
            "Treasuries",
            "yield curve",
            "10-year yield",
        ],
        16,
        phrase("국채 금리", "Treasury yields"),
    ),
    (
        &["서킷브레이커", "사이드카"],
        &["circuit breaker", "sidecar"],
        36,
        phrase("거래 일시 중단", "Trading halt"),
    ),
    (
        &["뉴욕증시", "나스닥", "S&P", "다우지수", "월가", "M7"],
        &[
            "Wall Street",
            "Nasdaq",
            "S&P 500",
            "S&P",
            "Dow",
            "Dow Jones",
            "stock market",
            "stock futures",
            "US stocks",
            "U.S. stocks",
            "Magnificent Seven",
        ],
        18,
        phrase("미국 증시", "US market"),
    ),
    (
        &["코스피", "코스닥"],
        &[
            "KOSPI",
            "Kospi",
            "KOSDAQ",
            "Kosdaq",
            "Korean stocks",
            "Korean shares",
            "Seoul shares",
            "Seoul stocks",
        ],
        14,
        phrase("국내 증시", "Korean market"),
    ),
    (
        &["수출", "무역수지", "경상수지"],
        &[
            "exports",
            "trade surplus",
            "trade deficit",
            "trade balance",
            "current account",
            "Balance of Payments",
        ],
        14,
        phrase("수출", "Exports"),
    ),
    (
        &["국제유가", "유가", "OPEC"],
        &[
            "oil price",
            "crude",
            "OPEC",
            "OPEC+",
            "Brent",
            "WTI",
            "oil rises",
            "oil falls",
            "oil jumps",
            "oil slides",
            "oil surges",
        ],
        14,
        phrase("유가", "Oil"),
    ),
    (
        &[
            "공매도",
            "금투세",
            "금융투자소득세",
            "상법 개정",
            "밸류업",
            "양도세",
        ],
        &[
            "short-selling ban",
            "short selling ban",
            "capital gains tax",
            "financial investment income tax",
            "Commercial Act",
            "Value-up",
        ],
        18,
        phrase("증시 제도", "Market rules"),
    ),
    (
        &[],
        &["gold price", "silver price", "copper price"],
        12,
        phrase("금속", "Metals"),
    ),
    (
        &["반도체"],
        &["semiconductor", "chip", "chipmaker"],
        10,
        phrase("반도체", "Chips"),
    ),
    (
        &["가계부채", "부동산 PF", "주택담보대출"],
        &["household debt", "household credit", "mortgage lending"],
        12,
        phrase("가계부채", "Household debt"),
    ),
];

const COMPANY: Words = &[
    (
        &["상장폐지", "거래정지", "거래 정지"],
        &[
            "delisting",
            "delisted",
            "delist",
            "trading halt",
            "trading halted",
            "trading suspended",
        ],
        42,
        phrase("거래정지·상장폐지", "Halt or delisting"),
    ),
    (
        &["횡령", "배임", "분식회계", "압수수색"],
        &[
            "embezzlement",
            "accounting fraud",
            "fraud",
            "raided",
            "criminal probe",
            "indicted",
        ],
        38,
        phrase("횡령·수사", "Fraud or probe"),
    ),
    (
        &["유상증자", "감자", "전환사채", "CB 발행"],
        &[
            "share offering",
            "stock offering",
            "rights offering",
            "convertible bond",
            "convertible note",
            "capital reduction",
            "dilution",
        ],
        34,
        phrase("주식 수 변동", "Share count"),
    ),
    (
        &["회생절차", "법정관리", "부도", "파산"],
        &[
            "bankruptcy",
            "Chapter 11",
            "insolvency",
            "court receivership",
            "bankrupt",
        ],
        42,
        phrase("회생·부도", "Insolvency"),
    ),
    (
        &["인수", "합병", "M&A", "매각", "분할"],
        &[
            "acquisition",
            "acquire",
            "acquires",
            "merger",
            "merge",
            "takeover",
            "M&A",
            "spin-off",
            "spinoff",
            "divest",
        ],
        20,
        phrase("인수·합병", "M&A"),
    ),
    (
        &["실적", "영업이익", "영업손실", "어닝", "매출", "가이던스"],
        &[
            "earnings",
            "revenue",
            "operating profit",
            "operating income",
            "operating loss",
            "net income",
            "profit",
            "guidance",
            "quarterly results",
            "sales growth",
        ],
        20,
        phrase("실적", "Earnings"),
    ),
    (
        &["공급계약", "공급 계약", "수주", "계약 체결"],
        &[
            "supply deal",
            "supply contract",
            "supply agreement",
            "contract",
            "orders",
            "order backlog",
            "wins order",
        ],
        18,
        phrase("수주·계약", "Orders & contracts"),
    ),
    (
        &["자사주", "주식분할", "액면분할", "소각"],
        &[
            "buyback",
            "share repurchase",
            "stock split",
            "share cancellation",
        ],
        18,
        phrase("자사주", "Buyback or split"),
    ),
    (&["배당"], &["dividend"], 12, phrase("배당", "Dividend")),
    (
        &["급락", "폭락", "하한가", "급등", "폭등", "상한가"],
        &[
            "plunge",
            "plummet",
            "crash",
            "soar",
            "surge",
            "skyrocket",
            "tumble",
            "nosedive",
            "selloff",
            "sell-off",
        ],
        16,
        phrase("주가 급변", "Sharp move"),
    ),
    (
        &["신고가", "신저가", "최고가", "최저가"],
        &[
            "record high",
            "all-time high",
            "52-week high",
            "52-week low",
            "record low",
        ],
        12,
        phrase("신고가·신저가", "New high or low"),
    ),
    (
        &["리콜", "화재", "폭발", "사고"],
        &["recall", "explosion", "fire at", "accident", "outage"],
        18,
        phrase("사고·리콜", "Accident or recall"),
    ),
    (
        &["소송", "제재", "과징금", "특허"],
        &[
            "lawsuit",
            "sues",
            "sued",
            "sanction",
            "fined",
            "antitrust",
            "patent",
        ],
        15,
        phrase("소송·제재", "Lawsuit or penalty"),
    ),
    (
        &["파업", "노조"],
        &["strike vote", "union", "walkout", "workers strike"],
        12,
        phrase("노사", "Labor"),
    ),
    (
        &["목표주가", "목표가", "투자의견"],
        &["price target", "downgrade", "downgraded", "upgraded"],
        8,
        phrase("목표주가", "Price target"),
    ),
];

pub fn found(text: &str, words: Words) -> Vec<(i32, Phrase)> {
    let hits = words.iter().filter(|(korean, english, ..)| {
        if is_english() {
            english::has(text, english)
        } else {
            korean.iter().any(|word| text.contains(word))
        }
    });
    let mut hits: Vec<_> = hits
        .map(|(.., points, reason)| (*points, *reason))
        .collect();
    hits.sort_by_key(|(points, _)| -points);
    hits
}

/// Pairs of letters, which titles about the same thing share.
fn pairs(title: &str) -> HashSet<u64> {
    let letters: Vec<char> = title
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    let pair = |w: &[char]| (u64::from(w[0]) << 32) | u64::from(w[1]);
    letters.windows(2).map(pair).collect()
}

/// Amounts and rates in a title, such as `170만`, `9조` and `258.5%`. Two titles with the same one
/// are seldom about different things. Dates and small counts say nothing.
fn amounts(title: &str) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut rest = title;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        rest = &rest[start..];
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','));
        let (number, after) = rest.split_at(end.unwrap_or(rest.len()));
        let number = number.trim_end_matches(['.', ',']);
        let unit = after.chars().next().unwrap_or(' ');
        let is_large = matches!(unit, '조' | '억' | '만') || (unit == '%' && number.len() > 1);
        if is_large {
            found.insert(format!("{}{unit}", number.replace(',', "")));
        }
        rest = after;
    }
    found
}

/// The exchange whose day a title sums up.
fn summed_up(title: &str) -> Option<&'static str> {
    let way = ["마감", "하락", "상승", "출발", "혼조", "반등"];
    let is_sum = way.iter().any(|word| title.contains(word));
    let exchanges = ["뉴욕증시", "코스피"];
    exchanges
        .into_iter()
        .find(|name| is_sum && title.contains(name))
}

/// What a title is compared by.
struct Gist {
    /// Pairs of letters, or words in English.
    pieces: HashSet<u64>,
    amounts: HashSet<String>,
    summed_up: Option<&'static str>,
    at: Option<Time>,
}

impl Gist {
    fn of(article: &Article) -> Self {
        let title = &article.title;
        let (pieces, amounts, summed_up) = match is_english() {
            true => (
                english::words(title),
                english::amounts(title),
                english::summed_up(title),
            ),
            false => (pairs(title), amounts(title), summed_up(title)),
        };
        Self {
            pieces,
            amounts,
            summed_up,
            at: article.at,
        }
    }

    fn is_same_story(&self, other: &Self) -> bool {
        let shorter = self.pieces.len().min(other.pieces.len());
        if shorter < if is_english() { 3 } else { 6 } {
            return false;
        }
        // Everybody sums up the same day.
        let hours = self
            .at
            .zip(other.at)
            .map(|(a, b)| (a - b).num_hours().abs());
        if self.summed_up.is_some()
            && self.summed_up == other.summed_up
            && hours.is_some_and(|hours| hours < 10)
        {
            return true;
        }
        let common = self.pieces.intersection(&other.pieces).count();
        let has_amount = self.amounts.intersection(&other.amounts).next().is_some();
        if is_english() {
            // The name of a company and one word more are no story.
            return match has_amount {
                true => common > 1 && common * 3 > shorter,
                false => common > 2 && common * 2 > shorter,
            };
        }
        // A half of the letters, or a quarter with the same amount.
        common * if has_amount { 4 } else { 2 } > shorter
    }
}

/// Of each scope, so that one of them doesn't leave the others without any.
const MOST: usize = 100;

/// Joins articles about the same story, and sorts them by how much they matter now.
pub fn rank(articles: &[Article], interests: &[Interest], now: Time) -> Vec<News> {
    struct Story<'a> {
        first: &'a Article,
        gist: Gist,
        publishers: HashSet<&'a str>,
    }
    let recent = |a: &&Article| {
        let oldest = if a.is_official {
            Duration::days(7)
        } else {
            Duration::days(3)
        };
        a.at.is_none_or(|at| now - at < oldest)
    };
    let mut sorted: Vec<&Article> = articles.iter().filter(recent).collect();
    // The story gets the newest title, unless the institution itself published it.
    sorted.sort_by_key(|a| (!a.is_official, std::cmp::Reverse(a.at)));
    let mut stories: Vec<Story> = Vec::new();
    for article in sorted {
        let gist = Gist::of(article);
        match stories.iter_mut().find(|s| s.gist.is_same_story(&gist)) {
            Some(story) => {
                story.publishers.insert(&article.publisher);
            }
            None => stories.push(Story {
                first: article,
                gist,
                publishers: HashSet::from([article.publisher.as_str()]),
            }),
        }
    }

    let ranked = stories.into_iter().filter_map(|story| {
        let article = story.first;
        let named: Vec<&Interest> = interests
            .iter()
            .filter(|i| names(&article.title, &i.name))
            .collect();
        let title = match is_english() {
            true => Cow::Owned(english::cleaned(&article.title)),
            false => Cow::Borrowed(article.title.as_str()),
        };
        let mut economy = found(&title, ECONOMY);
        // `Stocks close lower as oil surges`.
        let wall_street = (18, phrase("미국 증시", "US market"));
        if is_english()
            && story.gist.summed_up == Some("Wall Street")
            && !economy.contains(&wall_street)
        {
            economy.push(wall_street);
            economy.sort_by_key(|(points, _)| -points);
        }
        let company = found(&title, COMPANY);
        let is_economy = article.is_official || !economy.is_empty();
        let sectors = subject::sectors(&title);
        // About a field there is a lot that moves no price.
        let moves = !company.is_empty() || story.publishers.len() > 2;
        if !is_economy && named.is_empty() && (sectors.is_empty() || !moves) {
            return None;
        }
        let names: Vec<&str> = named.iter().map(|i| i.name.as_str()).collect();
        let scope = match article.is_official {
            true => Scope::Market,
            false => subject::scope(&title, &economy, &sectors, &names),
        };
        let official_theme = || match article.publisher == ANALYSIS.get() {
            true => Theme::Growth,
            false => Theme::Rates,
        };
        let mut themes = economy
            .iter()
            .filter_map(|(_, reason)| subject::theme(*reason));
        let theme = match scope {
            Scope::Market => themes.next().or(article.is_official.then(official_theme)),
            _ => None,
        };
        let mut topics: Vec<Topic> = Vec::new();
        for topic in named.iter().filter_map(|i| i.topic) {
            if !topics.contains(&topic) {
                topics.push(topic);
            }
        }
        // News of one company aren't about the economy because they mention chips.
        if article.is_official
            || (is_economy && named.is_empty())
            || economy.iter().any(|e| e.0 >= 20)
        {
            topics.push(Topic::Economy);
        }
        let mut words = economy;
        if scope != Scope::Market {
            words.extend(company);
            words.sort_by_key(|(points, _)| -points);
        }
        // The second word counts half, the third a quarter.
        let points: i32 = words
            .iter()
            .take(3)
            .enumerate()
            .map(|(n, (p, _))| p >> n)
            .sum();
        let others = story.publishers.len() as i32 - 1;
        let hours = article
            .at
            .map_or(24, |at| (now - at).num_hours().clamp(0, 72)) as i32;
        let own = if topics.contains(&Topic::Holding) {
            12
        } else if topics.contains(&Topic::Watched) {
            6
        } else {
            0
        };
        // Officials also publish a lot of routine.
        let official = if article.is_official && !words.is_empty() {
            14
        } else {
            0
        };
        let importance = 30 + points + own + official + (others * 7).min(28) - hours / 2;
        let mut reasons: Vec<String> = words.iter().take(2).map(|(_, r)| (*r).into()).collect();
        if article.is_official {
            reasons.insert(0, tr!("공식 발표", "Official").into());
        }
        if story.publishers.len() > 1 {
            reasons.push(trf!("{}개 매체 보도", "{} outlets", story.publishers.len()));
        }
        Some(News {
            id: article.url.clone(),
            title: article.title.clone(),
            publisher: article.publisher.clone(),
            url: article.url.clone(),
            summary: article.summary.clone(),
            at: article.at,
            topics,
            scope,
            theme,
            sectors,
            symbols: named.iter().map(|i| i.symbol.clone()).collect(),
            importance: importance.clamp(0, 100) as u8,
            reasons,
            origin: Origin::Live,
        })
    });
    let mut ranked: Vec<News> = ranked.collect();
    ranked.sort_by_key(|n| std::cmp::Reverse((n.importance, n.at)));
    let mut counts: HashMap<Scope, usize> = HashMap::new();
    ranked.retain(|news| {
        let count = counts.entry(news.scope).or_default();
        *count += 1;
        *count <= MOST
    });
    ranked
}

#[cfg(test)]
mod tests {
    use vs_core::{Language, speak_here};

    use super::*;

    fn now() -> Time {
        time("Fri, 01 Jan 2027 16:00:00 +0900").unwrap()
    }

    fn written(title: &str, publisher: &str, hours: i64) -> Article {
        Article {
            title: title.into(),
            publisher: publisher.into(),
            url: format!("https://example.com/{publisher}/{hours}/{}", title.len()),
            summary: None,
            at: Some(now() - Duration::hours(hours)),
            is_official: false,
        }
    }

    fn interest(symbol: &str, name: &str, topic: Topic) -> Interest {
        Interest {
            symbol: Symbol::new(symbol),
            name: name.into(),
            topic: Some(topic),
        }
    }

    #[test]
    fn feeds_are_read_with_their_quirks() {
        let feed = r#"<rss><channel><title>x</title>
<item><title><![CDATA[코스피 &quot;하락&quot;]]></title><link><![CDATA[https://a.kr/1?a=1&b=2]]></link>
<pubDate>Fri, 01 Jan 2027 14:08:15 +09:00</pubDate>
<description><![CDATA[&lt;p&gt;금리 &amp;nbsp;<b>동결</b>&lt;/p&gt;]]></description></item>
<item><title>R&amp;D 투자 - 머니</title><link>https://b.kr/2?a=1&amp;b=2</link><source url="https://b.kr">머니</source>
<pubDate>Fri, 01 Jan 2027 06:05:18 GMT</pubDate><description>&lt;a href="x"&gt;R&amp;amp;D&lt;/a&gt;</description></item>
<item><title>[표] 환율</title><link>https://b.kr/3</link></item>
<item><title>나쁜 주소</title><link>javascript:alert(1)</link></item>
</channel></rss>"#;
        let articles = read(feed.as_bytes(), "가나", false);
        assert_eq!(articles.len(), 2);
        assert_eq!(articles[0].title, "코스피 \"하락\"");
        assert_eq!(articles[0].url, "https://a.kr/1?a=1&b=2");
        assert_eq!(articles[0].summary.as_deref(), Some("금리 동결"));
        assert_eq!(
            articles[0].at.unwrap().to_rfc3339(),
            "2027-01-01T14:08:15+09:00"
        );
        assert_eq!(articles[1].title, "R&D 투자");
        assert_eq!(articles[1].publisher, "머니");
        assert_eq!(articles[1].url, "https://b.kr/2?a=1&b=2");
        assert_eq!(
            articles[1].at.unwrap().to_rfc3339(),
            "2027-01-01T15:05:18+09:00"
        );
    }

    #[test]
    fn longer_names_are_other_companies() {
        assert!(names("LG, 배당 확대", "LG"));
        assert!(names("[단독] LG가 산다", "LG"));
        assert!(!names("LG전자 급등", "LG"));
        assert!(!names("LG이노텍 급등", "LG"));
        assert!(!names("신한국전력", "한국전력"));
        assert!(names("'엔비디아' 급락", "엔비디아"));
    }

    #[test]
    fn preferred_shares_share_the_news() {
        let kr = |code: &str, name: &str| company(&Symbol::new(code), name);
        assert_eq!(kr("005935", "삼성전자우"), "삼성전자");
        assert_eq!(kr("005387", "현대차2우B"), "현대차");
        assert_eq!(kr("115960", "연우"), "연우");
        assert_eq!(company(&Symbol::new("GOOGL"), "알파벳 A"), "알파벳");
        assert_eq!(company(&Symbol::new("ASML"), "ASML 홀딩(ADR)"), "ASML");
        assert_eq!(company(&Symbol::new("TSM"), "TSMC(ADR)"), "TSMC");
        assert_eq!(company(&Symbol::new("NU"), "누 홀딩스"), "누 홀딩스");
    }

    #[test]
    fn one_story_from_many_publishers_is_one_article_that_matters_more() {
        let articles = [
            written("삼성전자, 4분기 영업이익 20조원 돌파", "가", 1),
            written("삼성전자 4분기 영업이익 20조 돌파…사상 최대", "나", 2),
            written("삼성전자 신제품 공개 행사 개최", "다", 1),
            written("동네 빵집 인기", "라", 1),
        ];
        let news = rank(
            &articles,
            &[interest("005930", "삼성전자", Topic::Holding)],
            now(),
        );
        assert_eq!(news.len(), 2);
        assert!(news[0].title.contains("20조원"));
        assert!(news[0].reasons.contains(&"2개 매체 보도".to_owned()));
        assert!(news[0].importance > news[1].importance);
        assert_eq!(news[0].topics, [Topic::Holding]);
    }

    #[test]
    fn rates_come_before_old_or_minor_news() {
        let articles = [
            written("연준, 기준금리 동결", "가", 1),
            written("반도체 장비 전시회 개막", "나", 1),
            written("한은 기준금리 인상 단행", "다", 60),
            written("원/달러 환율 마감", "라", 90),
        ];
        let news = rank(&articles, &[], now());
        let titles: Vec<&str> = news.iter().map(|n| n.title.as_str()).collect();
        assert_eq!(titles[0], "연준, 기준금리 동결");
        // Older than three days.
        assert_eq!(titles.len(), 3);
    }

    #[test]
    fn searches_ask_the_edition_of_the_language() {
        let nvidia = || search(&company(&Symbol::new("NVDA"), "NVIDIA Corporation"));
        assert!(nvidia().ends_with("when%3A2d&hl=ko&gl=KR&ceid=KR:ko"));
        assert_eq!(search_theme(Theme::Rates), None);
        speak_here(Language::English);
        let edition = "&hl=en-US&gl=US&ceid=US:en";
        let all = [
            nvidia(),
            search("Samsung Electronics"),
            search_theme(Theme::Korea).unwrap(),
            search_sector(Sector::Chips),
        ];
        assert!(all.iter().all(|url| url.ends_with(edition)));
        assert!(all[0].contains("?q=%22NVIDIA%22%20%28stock%20OR"));
        assert!(all[1].contains("?q=%22Samsung%20Electronics%22%20%28"));
        for url in Theme::ALL.into_iter().filter_map(search_theme) {
            // Three bytes of a letter in Korean start with this.
            assert!(!url.contains("%E"), "{url}");
        }
        for url in Sector::ALL.map(search_sector) {
            assert!(!url.contains("%E"), "{url}");
        }
    }

    #[test]
    fn titles_in_english_are_sorted_like_those_in_korean() {
        speak_here(Language::English);
        let articles = [
            written("Fed raises interest rates, Nvidia slips", "A", 1),
            written("Why Nvidia Stock Fell Despite a Calm Fed", "B", 1),
            written(
                "Nvidia to invest $6.8 billion in Samsung Electro-Mechanics",
                "C",
                2,
            ),
            written("Nvidia invests $6.8bn in Korean chip substrates", "D", 3),
            written("Stocks Settle Lower as Crude Oil Surges", "E", 1),
            written("Dow, S&P 500 fall on oil fears", "F", 2),
            written("Semiconductor exports hit a record high", "G", 1),
            written("Price Target for a bakery raised", "H", 1),
            written("A cat was rescued", "I", 1),
        ];
        let interests = [
            interest("NVDA", "NVIDIA", Topic::Holding),
            interest("005930", "Samsung Electronics", Topic::Watched),
            interest("TGT", "Target", Topic::Watched),
        ];
        let news = rank(&articles, &interests, now());
        let of = |start: &str| news.iter().find(|n| n.title.starts_with(start));
        let scope = |start: &str| of(start).map(|n| (n.scope, n.theme));
        assert_eq!(
            scope("Fed raises"),
            Some((Scope::Market, Some(Theme::Rates)))
        );
        assert_eq!(scope("Why Nvidia"), Some((Scope::Company, None)));
        let deal = of("Nvidia to invest").unwrap();
        assert_eq!(deal.symbols, [Symbol::new("NVDA")]);
        assert!(deal.reasons.contains(&"2 outlets".to_owned()));
        assert_eq!(
            scope("Stocks Settle"),
            Some((Scope::Market, Some(Theme::America)))
        );
        assert_eq!(of("Dow, S&P"), None);
        let exports = of("Semiconductor exports").unwrap();
        assert_eq!(exports.scope, Scope::Sector);
        assert_eq!(exports.sectors, [Sector::Chips]);
        assert!(of("A cat").is_none() && of("Price Target").is_none());
        let is_ascii = |n: &News| n.reasons.iter().all(|reason| reason.is_ascii());
        assert!(news.iter().all(is_ascii), "{news:?}");
    }

    /// `VS_RSS=/tmp/rss cargo test -p vs-data feeds_look -- --ignored --nocapture`
    #[test]
    #[ignore = "needs downloaded feeds"]
    fn real_feeds_look_right() {
        let mut names = ["삼성전자", "테슬라"];
        if std::env::var("VS_LANGUAGE").is_ok_and(|language| language == "english") {
            speak_here(Language::English);
            names = ["Samsung Electronics", "Apple"];
        }
        let dir = std::env::var("VS_RSS").unwrap();
        let mut articles = Vec::new();
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let read = read(
                &std::fs::read(&path).unwrap(),
                &name,
                name == "fed" || name == "bok",
            );
            println!(
                "{name}: {} dated {}",
                read.len(),
                read.iter().filter(|a| a.at.is_some()).count()
            );
            articles.extend(read);
        }
        let interests = [
            interest("005930", names[0], Topic::Holding),
            interest("TSLA", names[1], Topic::Watched),
        ];
        for news in rank(&articles, &interests, crate::newsroom::now())
            .iter()
            .take(45)
        {
            println!(
                "{:3} {:?} {} [{}] {:?}",
                news.importance, news.topics, news.title, news.publisher, news.reasons
            );
        }
        let all = rank(&articles, &interests, crate::newsroom::now());
        for scope in [Scope::Market, Scope::Sector, Scope::Company] {
            let list = all.iter().filter(|news| news.scope == scope);
            println!("\n{scope:?}: {}", list.clone().count());
            for news in list.take(40) {
                let theme = news.theme.map_or("", Theme::name);
                let sectors: Vec<&str> = news.sectors.iter().map(|s| s.name()).collect();
                println!(
                    "{:3} {theme} {sectors:?} {} {:?}",
                    news.importance, news.title, news.reasons
                );
            }
        }
    }
}
