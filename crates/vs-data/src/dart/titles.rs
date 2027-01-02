//! Titles of Korean filings in English. They are always written in the same way, so they can be
//! looked up. One that isn't here stays as it is: a guess could say the opposite.

/// Without spaces, and with the same dot everywhere.
const TITLES: &[(&str, &str)] = &[
    // Reports.
    ("사업보고서", "Annual report"),
    ("반기보고서", "Half-year report"),
    ("분기보고서", "Quarterly report"),
    ("감사보고서", "Audit report"),
    ("연결감사보고서", "Consolidated audit report"),
    ("감사보고서제출", "Audit report filed"),
    (
        "사업보고서제출기한연장신고서",
        "Extension for annual report",
    ),
    (
        "반기보고서제출기한연장신고서",
        "Extension for half-year report",
    ),
    (
        "분기보고서제출기한연장신고서",
        "Extension for quarterly report",
    ),
    ("기업지배구조보고서공시", "Corporate governance report"),
    ("지속가능경영보고서등관련사항", "Sustainability report"),
    ("기업가치제고계획", "Value-up plan"),
    ("기업가치제고계획예고", "Value-up plan announced"),
    // Results.
    ("영업(잠정)실적", "Preliminary results"),
    (
        "연결재무제표기준영업(잠정)실적",
        "Preliminary consolidated results",
    ),
    ("영업실적등에대한전망", "Guidance"),
    (
        "연결재무제표기준영업실적등에대한전망",
        "Consolidated guidance",
    ),
    ("결산실적공시예고", "Date of results announced"),
    (
        "매출액또는손익구조30%(대규모법인은15%)이상변경",
        "Large change in revenue or profit",
    ),
    (
        "매출액또는손익구조30%(대규모법인은15%)이상변동",
        "Large change in revenue or profit",
    ),
    // Dividends.
    ("현금·현물배당결정", "Dividend declared"),
    (
        "현금·현물배당을위한주주명부폐쇄(기준일)결정",
        "Record date for dividend set",
    ),
    ("주식배당결정", "Stock dividend declared"),
    ("분기배당결정", "Quarterly dividend declared"),
    ("중간배당결정", "Interim dividend declared"),
    // Shares.
    ("유상증자결정", "Decision to issue new shares"),
    ("무상증자결정", "Decision on bonus issue"),
    ("유무상증자결정", "Decision on rights and bonus issue"),
    ("유상증자최종발행가액확정", "Final price of new shares set"),
    ("유상증자1차발행가액결정", "First price of new shares set"),
    ("감자결정", "Decision to reduce capital"),
    ("감자완료", "Capital reduction completed"),
    ("전환사채권발행결정", "Decision to issue convertible bonds"),
    (
        "신주인수권부사채권발행결정",
        "Decision to issue bonds with warrants",
    ),
    ("교환사채권발행결정", "Decision to issue exchangeable bonds"),
    (
        "상각형조건부자본증권발행결정",
        "Decision to issue contingent capital",
    ),
    ("전환가액의조정", "Conversion price adjusted"),
    (
        "신주인수권행사가액의조정",
        "Warrant exercise price adjusted",
    ),
    ("교환가액의조정", "Exchange price adjusted"),
    ("전환청구권행사", "Convertible bonds converted"),
    ("신주인수권행사", "Warrants exercised"),
    ("교환청구권행사", "Exchange right exercised"),
    (
        "전환사채(해외전환사채포함)발행후만기전사채취득",
        "Convertible bonds bought back early",
    ),
    ("자기주식취득결정", "Decision to buy back shares"),
    ("자기주식처분결정", "Decision to sell treasury shares"),
    (
        "자기주식취득신탁계약체결결정",
        "Decision on buyback trust contract",
    ),
    (
        "자기주식취득신탁계약해지결정",
        "Decision to end buyback trust contract",
    ),
    ("자기주식취득결과보고서", "Report on completed buyback"),
    ("자기주식처분결과보고서", "Report on treasury shares sold"),
    (
        "신탁계약에의한취득상황보고서",
        "Report on buyback through trust",
    ),
    ("신탁계약해지결과보고서", "Report on buyback trust ended"),
    ("주식소각결정", "Decision to cancel shares"),
    ("주식분할결정", "Decision to split shares"),
    ("주식병합결정", "Decision to consolidate shares"),
    ("주식매수선택권부여에관한신고", "Stock options granted"),
    ("주식매수선택권행사", "Stock options exercised"),
    ("증권신고서(지분증권)", "Registration statement (equity)"),
    ("증권신고서(채무증권)", "Registration statement (debt)"),
    ("증권신고서(합병)", "Registration statement (merger)"),
    ("증권신고서(분할)", "Registration statement (spin-off)"),
    ("증권신고서", "Registration statement"),
    ("투자설명서", "Prospectus"),
    ("예비투자설명서", "Preliminary prospectus"),
    ("간이투자설명서", "Short prospectus"),
    ("일괄신고서", "Shelf registration"),
    ("일괄신고추가서류", "Shelf registration supplement"),
    ("증권발행실적보고서", "Report on securities issued"),
    ("증권발행결과", "Result of securities issue"),
    ("소액공모공시서류", "Small offering documents"),
    ("효력발생안내", "Registration effective"),
    ("추가상장", "Additional listing"),
    // Who owns it.
    (
        "임원·주요주주특정증권등소유상황보고서",
        "Insider ownership report",
    ),
    (
        "임원·주요주주특정증권등거래계획보고서",
        "Insider trading plan",
    ),
    ("주식등의대량보유상황보고서", "Large shareholding report"),
    (
        "최대주주등소유주식변동신고서",
        "Change in shares of largest shareholder",
    ),
    ("최대주주변경", "Largest shareholder changed"),
    (
        "최대주주변경을수반하는주식양수도계약체결",
        "Share sale changing the largest shareholder",
    ),
    (
        "최대주주변경을수반하는주식담보제공계약체결",
        "Share pledge that may change the largest shareholder",
    ),
    ("주식등의공개매수신고서", "Tender offer statement"),
    ("공개매수신고서", "Tender offer statement"),
    ("공개매수결과보고서", "Result of tender offer"),
    ("공개매수에관한의견표명서", "Opinion on tender offer"),
    // Business.
    ("단일판매·공급계약체결", "Supply contract signed"),
    ("단일판매·공급계약해지", "Supply contract terminated"),
    ("신규시설투자등", "New facility investment"),
    ("유형자산취득결정", "Decision to buy property or equipment"),
    ("유형자산처분결정", "Decision to sell property or equipment"),
    ("유형자산양수결정", "Decision to buy property or equipment"),
    ("유형자산양도결정", "Decision to sell property or equipment"),
    (
        "타법인주식및출자증권취득결정",
        "Decision to buy a stake in another company",
    ),
    (
        "타법인주식및출자증권처분결정",
        "Decision to sell a stake in another company",
    ),
    (
        "타법인주식및출자증권양수결정",
        "Decision to buy a stake in another company",
    ),
    (
        "타법인주식및출자증권양도결정",
        "Decision to sell a stake in another company",
    ),
    ("영업양수결정", "Decision to acquire a business"),
    ("영업양도결정", "Decision to sell a business"),
    ("회사합병결정", "Decision to merge"),
    ("회사분할결정", "Decision to spin off"),
    ("회사분할합병결정", "Decision to spin off and merge"),
    (
        "주식교환·이전결정",
        "Decision on share exchange or transfer",
    ),
    ("합병등종료보고서", "Report on completed merger"),
    ("합병등종료보고서(합병)", "Report on completed merger"),
    ("합병등종료보고서(분할)", "Report on completed spin-off"),
    ("특허권취득", "Patent acquired"),
    ("기술도입·이전계약체결", "Technology contract signed"),
    ("투자판단관련주요경영사항", "Material management matter"),
    ("기타경영사항", "Other management matter"),
    ("기타주요경영사항", "Other material management matter"),
    ("장래사업·경영계획", "Business plan"),
    (
        "수시공시의무관련사항",
        "Matter subject to timely disclosure",
    ),
    ("주요사항보고서", "Report on material facts"),
    ("타인에대한채무보증결정", "Decision to guarantee debt"),
    ("타인에대한담보제공결정", "Decision to provide collateral"),
    ("금전대여결정", "Decision to lend money"),
    ("단기차입금증가결정", "Decision to raise short-term debt"),
    ("단기차입금감소결정", "Decision to cut short-term debt"),
    ("채무인수결정", "Decision to assume debt"),
    ("자산재평가실시결정", "Decision to revalue assets"),
    ("생산중단", "Production halted"),
    ("생산재개", "Production resumed"),
    ("영업정지", "Operations suspended"),
    ("재해발생", "Accident"),
    // Trouble.
    ("소송등의제기·신청", "Lawsuit filed"),
    ("소송등의판결·결정", "Court decision"),
    (
        "소송등의제기·신청(경영권분쟁소송)",
        "Lawsuit over control filed",
    ),
    (
        "소송등의판결·결정(경영권분쟁소송)",
        "Court decision on control",
    ),
    (
        "횡령·배임혐의발생",
        "Embezzlement or breach of trust alleged",
    ),
    (
        "횡령·배임사실확인",
        "Embezzlement or breach of trust confirmed",
    ),
    ("벌금등의부과", "Fine imposed"),
    ("회생절차개시신청", "Application for court receivership"),
    ("회생절차개시결정", "Court receivership begins"),
    ("회생절차종결결정", "Court receivership ends"),
    ("파산신청", "Bankruptcy petition"),
    ("파산선고", "Declared bankrupt"),
    ("부도발생", "Default"),
    ("대출원리금연체사실발생", "Loan payments overdue"),
    ("사채원리금미지급발생", "Bond payments missed"),
    // Meetings and people.
    ("주주총회소집결의", "Shareholder meeting called"),
    ("주주총회소집공고", "Notice of shareholder meeting"),
    ("정기주주총회결과", "Results of annual shareholder meeting"),
    ("임시주주총회결과", "Results of special shareholder meeting"),
    ("의결권대리행사권유참고서류", "Proxy materials"),
    ("참고서류", "Proxy materials"),
    ("주주명부폐쇄기간또는기준일설정", "Record date set"),
    ("대표이사변경", "CEO changed"),
    ("대표이사(대표집행임원)변경", "CEO changed"),
    (
        "사외이사의선임·해임또는중도퇴임에관한신고",
        "Outside director appointed or left",
    ),
    (
        "감사·감사위원회위원중도퇴임",
        "Auditor or audit committee member left",
    ),
    ("상호변경안내", "Name changed"),
    ("상호변경", "Name changed"),
    ("본점소재지변경", "Head office moved"),
    // Groups of companies.
    (
        "동일인등출자계열회사와의상품·용역거래",
        "Transactions with affiliates",
    ),
    (
        "동일인등출자계열회사와의상품·용역거래변경",
        "Change in transactions with affiliates",
    ),
    (
        "특수관계인과의내부거래",
        "Transactions with related parties",
    ),
    ("특수관계인에대한출자", "Investment in related party"),
    (
        "특수관계인의유상증자참여",
        "Related party joins share issue",
    ),
    ("특수관계인으로부터자금차입", "Loan from related party"),
    ("특수관계인에대한자금대여", "Loan to related party"),
    (
        "특수관계인으로부터부동산임차",
        "Property leased from related party",
    ),
    (
        "특수관계인에대한부동산임대",
        "Property leased to related party",
    ),
    (
        "약관에의한금융거래시계열금융회사의거래상대방의공시",
        "Financial dealings with affiliate",
    ),
    ("대규모기업집단현황공시", "Status of business group"),
    (
        "지급수단별·지급기간별지급금액및분쟁조정기구에관한사항",
        "Payments to subcontractors",
    ),
    // The exchange.
    ("기업설명회(IR)개최", "Investor meeting"),
    ("조회공시요구", "Exchange asks for disclosure"),
    (
        "조회공시요구(풍문또는보도)",
        "Exchange asks about rumors or reports",
    ),
    (
        "조회공시요구(현저한시황변동)",
        "Exchange asks about unusual trading",
    ),
    (
        "조회공시요구(풍문또는보도)에대한답변",
        "Answer to exchange about rumors or reports",
    ),
    (
        "조회공시요구(현저한시황변동)에대한답변",
        "Answer to exchange about unusual trading",
    ),
    ("풍문또는보도에대한해명", "Statement on rumors or reports"),
    ("주권매매거래정지", "Trading halted"),
    ("주권매매거래정지해제", "Trading resumes"),
    ("매매거래정지및재개", "Trading halt and resumption"),
    ("주권매매거래정지기간변경", "Period of trading halt changed"),
    ("관리종목지정", "Designated as administrative issue"),
    ("관리종목지정해제", "Administrative issue status lifted"),
    (
        "관리종목지정우려예고",
        "Warning of administrative issue status",
    ),
    ("투자주의종목지정", "Investment caution designation"),
    ("투자경고종목지정", "Investment warning designation"),
    (
        "투자경고종목지정예고",
        "Notice of investment warning designation",
    ),
    ("투자경고종목지정해제", "Investment warning lifted"),
    ("투자위험종목지정", "Investment risk designation"),
    ("불성실공시법인지정", "Named for unfaithful disclosure"),
    ("불성실공시법인지정예고", "Notice of unfaithful disclosure"),
    (
        "불성실공시법인미지정",
        "Not named for unfaithful disclosure",
    ),
    ("상장폐지", "Delisting"),
    ("주권상장폐지", "Delisting"),
    ("상장폐지결정", "Decision to delist"),
    ("기타시장안내", "Other market notice"),
];

/// What stands behind a title in brackets.
const NOTES: &[(&str, &str)] = &[
    ("공정공시", "fair disclosure"),
    ("자율공시", "voluntary"),
    ("안내공시", "notice"),
    ("자회사의주요경영사항", "subsidiary"),
    ("종속회사의주요경영사항", "subsidiary"),
    ("일반", "general"),
    ("약식", "short form"),
    ("미확정", "undecided"),
    ("확정", "confirmed"),
    ("부인", "denied"),
    ("중요사항", "major"),
    ("중요내용공시", "major"),
];

/// What stands before it: `[기재정정]`.
const MARKS: &[(&str, &str)] = &[
    ("기재정정", "Corrected"),
    ("첨부정정", "Attachment corrected"),
    ("첨부추가", "Attachment added"),
    ("변경등록", "Registration changed"),
    ("연장결정", "Extended"),
    ("발행조건확정", "Terms set"),
    ("정정명령부과", "Correction ordered"),
    ("정정제출요구", "Correction requested"),
];

fn find(all: &[(&str, &'static str)], text: &str) -> Option<&'static str> {
    let found = all.iter().find(|(korean, _)| *korean == text);
    found.map(|(_, english)| *english)
}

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
        marks.push_str(&format!("[{}] ", find(MARKS, mark)?));
        rest = after;
    }
    let mut notes: Vec<String> = Vec::new();
    loop {
        if let Some(name) = find(TITLES, rest) {
            let notes: String = notes.iter().rev().map(|n| format!(" ({n})")).collect();
            return Some(format!("{marks}{name}{notes}"));
        }
        let (before, note) = last_note(rest)?;
        if before == "주요사항보고서" {
            rest = note;
            continue;
        }
        notes.push(month(note).or_else(|| find(NOTES, note).map(Into::into))?);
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

    #[test]
    fn nothing_stands_there_twice() {
        for (i, (korean, english)) in TITLES.iter().enumerate() {
            assert!(TITLES[i + 1..].iter().all(|(other, _)| other != korean));
            assert!(english.is_ascii());
        }
    }
}
