//! What people call the figures of this page besides the names that stand there. Those come from
//! the lists that the page is drawn from, and a test sees to it that they fit together.

use vs_core::{Phrase, is_english, phrase};

/// What most people look for, as long as somebody has typed nothing.
pub const WELL_KNOWN: [Phrase; 9] = [
    phrase("PER", "P/E"),
    phrase("PBR", "P/B"),
    phrase("EV/EBITDA", "EV/EBITDA"),
    phrase("배당수익률", "Dividend yield"),
    phrase("ROE", "ROE"),
    phrase("영업이익률", "Operating margin"),
    phrase("EPS", "EPS"),
    phrase("잉여현금흐름(FCF)", "Free cash flow (FCF)"),
    phrase("부채비율", "Liabilities/equity"),
];

/// How something is called on the page, and its other names in Korean and in English.
const OTHERS: &[(Phrase, &[&str], &[&str])] = &[
    // The summary, and where something begins.
    (
        phrase("가격", "Price"),
        &["비싼지", "싼지", "밸류에이션", "주가 수준"],
        &["cheap", "expensive", "valuation"],
    ),
    (
        phrase("성장", "Growth"),
        &["성장성", "성장률"],
        &["growth rate"],
    ),
    (
        phrase("수익성", "Profitability"),
        &["이익률", "마진"],
        &["profit", "margins"],
    ),
    (
        phrase("재무 안전", "Financial health"),
        &["재무 건전성", "안정성", "빚 부담"],
        &["safety", "solvency", "debt burden", "leverage"],
    ),
    (
        phrase("주주환원", "Shareholder returns"),
        &["주주에게 돌려준 돈"],
        &["capital returns", "returned to shareholders"],
    ),
    (
        phrase("기업 가치", "Valuation"),
        &["모든 지표", "밸류에이션", "멀티플"],
        &["all figures", "multiples"],
    ),
    (
        phrase("주가 변화", "Price change"),
        &["등락률", "수익률", "주가 상승률"],
        &["performance", "returns", "price history"],
    ),
    (
        phrase("주가 위치와 변동", "Price range and volatility"),
        &["신고가", "이동평균"],
        &["moving average", "new high", "new low"],
    ),
    (
        phrase("실적의 모든 항목", "All reported items"),
        &["실적", "공시", "재무제표"],
        &[
            "results",
            "filings",
            "financial statements",
            "financials",
            "reports",
        ],
    ),
    (
        phrase("손익", "Income statement"),
        &["손익계산서"],
        &["profit and loss", "P&L", "earnings"],
    ),
    (
        phrase("현금흐름", "Cash flow"),
        &["현금흐름표", "캐시플로"],
        &["cash flow statement"],
    ),
    (
        phrase("재무 상태", "Balance sheet"),
        &["재무상태표", "대차대조표"],
        &["financial position"],
    ),
    (
        phrase("한 주의 몫", "Per share"),
        &["주당 지표", "주당 가치"],
        &["per-share figures"],
    ),
    (
        phrase("배당", "Dividends"),
        &["배당금", "배당주", "dividend"],
        &["payouts", "distributions"],
    ),
    (
        phrase("늘어난 속도", "Dividend growth"),
        &["배당 성장률", "배당 증가율", "연속 배당"],
        &[
            "dividend growth rate",
            "dividend streak",
            "consecutive raises",
            "increase",
        ],
    ),
    (
        phrase("배당 여력", "Dividend coverage"),
        &["순이익 대비 배당", "FCF 대비 배당", "배당 안전성"],
        &[
            "dividend safety",
            "dividend cover",
            "affordability",
            "payout of net income",
            "payout of FCF",
        ],
    ),
    (
        phrase("지난 배당", "Past dividends"),
        &[
            "다음 배당",
            "배당락일",
            "배당 기준일",
            "배당 지급일",
            "배당일",
        ],
        &[
            "next dividend",
            "ex-date",
            "ex-dividend date",
            "record date",
            "pay date",
            "dividend date",
            "dividend history",
        ],
    ),
    (
        phrase("같은 업종과 비교", "Industry comparison"),
        &["경쟁사", "동종업계", "업종 평균", "다른 회사와 비교"],
        &[
            "peers",
            "competitors",
            "rivals",
            "industry average",
            "industry median",
            "sector",
        ],
    ),
    (
        phrase("빌린 주식과 빌린 돈", "Borrowed shares and money"),
        &["수급"],
        &["supply and demand"],
    ),
    // What the market pays.
    (
        phrase("시가총액", "Market cap"),
        &["시총", "market cap"],
        &["market capitalization", "market value", "company size"],
    ),
    (
        phrase("기업가치(EV)", "Enterprise value (EV)"),
        &["EV", "이브이", "enterprise value"],
        &["EV", "firm value", "takeover value"],
    ),
    (
        phrase("PER", "P/E"),
        &["P/E", "피이알", "퍼", "주가수익비율"],
        &[
            "PER",
            "PE ratio",
            "price to earnings",
            "price/earnings",
            "price-earnings ratio",
            "earnings multiple",
            "earnings yield",
        ],
    ),
    (
        phrase("PBR", "P/B"),
        &["P/B", "피비알", "주가순자산비율"],
        &[
            "PBR",
            "PB ratio",
            "price to book",
            "price/book",
            "book multiple",
        ],
    ),
    (
        phrase("PSR", "P/S"),
        &["P/S", "피에스알", "주가매출비율"],
        &[
            "PSR",
            "PS ratio",
            "price to sales",
            "price/sales",
            "sales multiple",
        ],
    ),
    (
        phrase("EV/EBITDA", "EV/EBITDA"),
        &["이브이에비타", "에비타 배수"],
        &["EBITDA multiple", "enterprise multiple"],
    ),
    (
        phrase("PEG", "PEG"),
        &["피이지", "페그", "주가수익성장비율"],
        &["PEG ratio", "price earnings to growth"],
    ),
    (
        phrase("FCF 수익률", "FCF yield"),
        &["잉여현금흐름 수익률", "현금 수익률"],
        &["free cash flow yield", "cash yield"],
    ),
    (
        phrase("배당수익률", "Dividend yield"),
        &["배당률", "시가배당률", "dividend yield"],
        &["yield", "payout yield"],
    ),
    (
        phrase("자사주 매입 수익률", "Buyback yield"),
        &["바이백 수익률"],
        &["repurchase yield"],
    ),
    (
        phrase("주주환원 수익률", "Shareholder yield"),
        &["주주 수익률"],
        &["total yield"],
    ),
    // How the price has moved.
    (
        phrase("7일", "7 days"),
        &["1주일", "일주일", "7일 등락률"],
        &["1 week", "week", "7D", "1W"],
    ),
    (
        phrase("1개월", "1 month"),
        &["한 달", "1개월 등락률", "1개월 수익률"],
        &["month", "30 days", "1M"],
    ),
    (
        phrase("3개월", "3 months"),
        &["석 달", "3개월 등락률", "3개월 수익률"],
        &["quarter", "3M"],
    ),
    (
        phrase("6개월", "6 months"),
        &["반년", "6개월 등락률", "6개월 수익률"],
        &["half year", "6M"],
    ),
    (
        phrase("올해", "Year to date"),
        &["YTD", "연초 대비", "올해 등락률", "올해 수익률"],
        &["YTD", "this year"],
    ),
    (
        phrase("1년", "1 year"),
        &["12개월", "1년 등락률", "1년 수익률"],
        &["12 months", "1Y", "one year return"],
    ),
    (
        phrase("3년", "3 years"),
        &["3년 등락률", "3년 수익률"],
        &["3Y", "three year return"],
    ),
    (
        phrase("5년", "5 years"),
        &["5년 등락률", "5년 수익률"],
        &["5Y", "five year return"],
    ),
    (
        phrase("52주 최고가", "52-week high"),
        &["52주 신고가", "1년 최고가", "고점"],
        &["yearly high", "1-year high", "peak"],
    ),
    (
        phrase("52주 최저가", "52-week low"),
        &["52주 신저가", "1년 최저가", "저점"],
        &["yearly low", "1-year low", "bottom"],
    ),
    (
        phrase("최고가보다", "From 52-week high"),
        &["고점 대비", "최고가 대비"],
        &["below high", "off the high"],
    ),
    (
        phrase("최저가보다", "From 52-week low"),
        &["저점 대비", "최저가 대비"],
        &["above low", "off the low"],
    ),
    (
        phrase("50일 평균보다", "vs. 50-day average"),
        &["50일 이동평균선", "50일선"],
        &["50-day moving average", "50DMA", "MA50", "SMA 50"],
    ),
    (
        phrase("200일 평균보다", "vs. 200-day average"),
        &["200일 이동평균선", "200일선"],
        &["200-day moving average", "200DMA", "MA200", "SMA 200"],
    ),
    (
        phrase("1년 변동성", "1-year volatility"),
        &["변동성", "표준편차"],
        &["volatility", "standard deviation", "risk"],
    ),
    (
        phrase("1년 최대 낙폭", "1-year max drawdown"),
        &["MDD", "최대 낙폭", "엠디디"],
        &["MDD", "maximum drawdown", "drawdown"],
    ),
    (
        phrase("하루 평균 거래대금", "Avg. daily turnover"),
        &["거래대금", "거래량", "유동성"],
        &[
            "average daily turnover",
            "volume",
            "dollar volume",
            "liquidity",
            "ADV",
        ],
    ),
    // The reports.
    (
        phrase("매출", "Revenue"),
        &["매출액", "수익", "sales", "revenue"],
        &["sales", "turnover", "top line"],
    ),
    (
        phrase("매출총이익", "Gross profit"),
        &["매출이익", "gross profit"],
        &["gross income"],
    ),
    (
        phrase("연구개발비", "R&D"),
        &["R&D", "알앤디", "연구비"],
        &["research and development", "research"],
    ),
    (
        phrase("영업이익", "Operating income"),
        &["영업익", "영익", "operating income"],
        &["operating profit", "EBIT"],
    ),
    (
        phrase("감가상각비", "Depreciation (D&A)"),
        &["상각비", "depreciation"],
        &["amortization", "depreciation and amortization", "D&A"],
    ),
    (
        phrase("EBITDA", "EBITDA"),
        &["에비타", "상각 전 영업이익"],
        &["earnings before interest, taxes, depreciation and amortization"],
    ),
    (
        phrase("이자비용", "Interest expense"),
        &["이자", "interest"],
        &["interest", "interest paid"],
    ),
    (
        phrase("법인세", "Income tax"),
        &["세금", "tax"],
        &["taxes", "tax", "corporate tax"],
    ),
    (
        phrase("순이익", "Net income"),
        &["순익", "당기순이익", "순이득", "net income"],
        &["net profit", "profit", "earnings", "bottom line"],
    ),
    (
        phrase("매출 증가율", "Revenue growth"),
        &["매출 성장률"],
        &["sales growth"],
    ),
    (
        phrase("영업이익 증가율", "Operating income growth"),
        &["영업익 증가율", "영업이익 성장률"],
        &["operating profit growth"],
    ),
    (
        phrase("EBITDA 증가율", "EBITDA growth"),
        &["EBITDA 성장률", "에비타 증가율"],
        &[],
    ),
    (
        phrase("순이익 증가율", "Net income growth"),
        &["순익 증가율", "순이익 성장률", "이익 성장률"],
        &["profit growth", "earnings growth"],
    ),
    (
        phrase("EPS 증가율", "EPS growth"),
        &["EPS 성장률", "주당순이익 증가율"],
        &["earnings per share growth"],
    ),
    (
        phrase("잉여현금흐름 증가율", "Free cash flow growth"),
        &["FCF 증가율", "FCF 성장률"],
        &["FCF growth"],
    ),
    (
        phrase("매출총이익률", "Gross margin"),
        &["GPM", "매출이익률", "원가율", "gross margin"],
        &["GPM", "gross profit margin"],
    ),
    (
        phrase("연구개발비 비중", "R&D/revenue"),
        &["R&D 비중"],
        &[
            "R&D ratio",
            "R&D share",
            "R&D to sales",
            "research intensity",
        ],
    ),
    (
        phrase("영업이익률", "Operating margin"),
        &["OPM", "영업익률", "영업마진", "operating margin"],
        &["OPM", "operating profit margin", "EBIT margin"],
    ),
    (
        phrase("EBITDA 마진", "EBITDA margin"),
        &["에비타 마진", "EBITDA 이익률"],
        &[],
    ),
    (
        phrase("순이익률", "Net margin"),
        &["순익률", "순마진", "NPM", "net margin"],
        &[
            "NPM",
            "net profit margin",
            "profit margin",
            "net income margin",
        ],
    ),
    (
        phrase("ROE", "ROE"),
        &["알오이", "자기자본이익률", "자본이익률"],
        &["return on equity"],
    ),
    (
        phrase("ROA", "ROA"),
        &["알오에이", "총자산이익률", "자산이익률"],
        &["return on assets"],
    ),
    (
        phrase("ROIC", "ROIC"),
        &["로익", "투하자본이익률"],
        &["return on invested capital", "ROCE", "return on capital"],
    ),
    (
        phrase("자산 회전율", "Asset turnover"),
        &["총자산회전율"],
        &["total asset turnover"],
    ),
    (
        phrase("영업활동 현금흐름", "Operating cash flow"),
        &["영업현금흐름", "영업현금", "OCF", "CFO"],
        &["OCF", "CFO", "cash from operations"],
    ),
    (
        phrase("설비투자", "Capex"),
        &["CAPEX", "케펙스", "시설투자"],
        &["capital expenditure", "investment", "CAPEX"],
    ),
    (
        phrase("잉여현금흐름(FCF)", "Free cash flow (FCF)"),
        &["FCF", "잉여현금", "프리캐시플로", "free cash flow"],
        &["FCF", "free cash flow"],
    ),
    (
        phrase("FCF 마진", "FCF margin"),
        &["잉여현금흐름 마진", "FCF 이익률"],
        &["free cash flow margin"],
    ),
    (
        phrase("설비투자 비중", "Capex/revenue"),
        &["CAPEX 비중"],
        &["capex ratio", "capex to sales", "capital intensity"],
    ),
    (
        phrase("순이익 대비 영업현금", "Cash conversion"),
        &["이익의 질", "현금 전환율"],
        &["earnings quality", "operating cash flow to net income"],
    ),
    (
        phrase("자산", "Assets"),
        &["총자산", "자산총계", "asset"],
        &["total assets"],
    ),
    (
        phrase("부채", "Liabilities"),
        &["총부채", "부채총계", "빚", "liabilities"],
        &["total liabilities", "debt and payables"],
    ),
    (
        phrase("자본", "Equity"),
        &["자기자본", "자본총계", "순자산", "equity"],
        &[
            "shareholders' equity",
            "total equity",
            "book value",
            "net assets",
        ],
    ),
    (
        phrase("유동자산", "Current assets"),
        &["단기 자산"],
        &["short-term assets", "working capital"],
    ),
    (
        phrase("유동부채", "Current liabilities"),
        &["단기 부채", "1년 안에 갚을 빚"],
        &["short-term liabilities", "due within a year"],
    ),
    (
        phrase("현금", "Cash"),
        &["현금성 자산", "현금 보유액", "cash"],
        &[
            "cash and equivalents",
            "cash pile",
            "short-term investments",
        ],
    ),
    (
        phrase("차입금", "Debt"),
        &["빌린 돈", "빚", "이자 내는 빚", "debt"],
        &["borrowings", "total debt", "loans", "bonds"],
    ),
    (
        phrase("순차입금", "Net debt"),
        &["순부채", "net debt"],
        &["net borrowings", "net cash"],
    ),
    (
        phrase("부채비율", "Liabilities/equity"),
        &["빚 비율", "debt ratio"],
        &[
            "debt ratio",
            "debt to equity",
            "D/E",
            "gearing",
            "liabilities to equity",
        ],
    ),
    (
        phrase("유동비율", "Current ratio"),
        &["current ratio"],
        &["liquidity ratio", "working capital ratio"],
    ),
    (
        phrase("순차입금/EBITDA", "Net debt/EBITDA"),
        &["순부채/EBITDA", "빚 갚는 햇수"],
        &[
            "net debt to EBITDA",
            "leverage ratio",
            "years to repay debt",
        ],
    ),
    (
        phrase("이자보상배율", "Interest coverage"),
        &["이자보상비율", "이자 낼 능력"],
        &["interest cover", "times interest earned", "ICR"],
    ),
    (
        phrase("EPS", "EPS"),
        &["이피에스", "주당순이익"],
        &["earnings per share", "profit per share"],
    ),
    (
        phrase("BPS", "BPS"),
        &["비피에스", "주당순자산"],
        &["BVPS", "book value per share", "equity per share"],
    ),
    (
        phrase("주당 매출", "Revenue per share"),
        &["SPS"],
        &["SPS", "sales per share"],
    ),
    (
        phrase("주당 잉여현금흐름", "FCF per share"),
        &["주당 FCF"],
        &["free cash flow per share"],
    ),
    (
        phrase("주당 배당", "Dividend per share"),
        &["DPS", "주당 배당금", "디피에스"],
        &["DPS", "annual dividend"],
    ),
    (
        phrase("주식 수", "Number of shares"),
        &["발행주식수", "유통주식수", "희석", "shares"],
        &[
            "shares outstanding",
            "share count",
            "diluted shares",
            "dilution",
        ],
    ),
    (
        phrase("자사주 매입", "Buybacks"),
        &["바이백", "자기주식", "buyback"],
        &[
            "share repurchases",
            "stock buyback",
            "repurchase",
            "treasury shares",
        ],
    ),
    (
        phrase("배당성향", "Payout ratio"),
        &["payout", "페이아웃"],
        &["dividend payout", "payout"],
    ),
    (
        phrase("총주주환원율", "Total payout ratio"),
        &["주주환원율"],
        &["total shareholder return ratio", "shareholder payout"],
    ),
    (
        phrase("FCF 대비 환원", "Payout/FCF"),
        &["잉여현금흐름 대비 환원"],
        &["FCF payout ratio", "payout to free cash flow"],
    ),
    // What its owners got.
    (
        phrase("주가 대비", "Yield at current price"),
        &["최근 1년 배당수익률"],
        &["trailing yield", "current yield", "TTM yield"],
    ),
    (
        phrase("주기", "Frequency"),
        &["배당 주기", "분기 배당", "월 배당", "몇 번"],
        &[
            "dividend frequency",
            "quarterly dividend",
            "monthly dividend",
            "how often",
        ],
    ),
    (
        phrase("1년 배당", "Yearly dividends"),
        &["내 배당", "내가 받는 배당"],
        &["my dividends", "dividend income", "annual income"],
    ),
    (
        phrase("산 가격 대비", "Yield on cost"),
        &["매입가 대비", "YOC"],
        &["YOC", "yield on purchase price"],
    ),
    (
        phrase("마지막으로 줄어든 해", "Last cut"),
        &["배당 삭감", "배당컷", "배당 중단"],
        &["dividend cut", "dividend suspended"],
    ),
    // What is borrowed.
    (
        phrase("공매도", "Short selling"),
        &["공매도 비중", "숏", "short"],
        &["short", "short interest", "shorts", "short volume"],
    ),
    (
        phrase("빚내서 산 주식", "Bought on margin"),
        &["신용 잔고율", "신용 잔고", "신용융자", "빚투"],
        &["margin balance", "margin loan", "margin debt", "credit"],
    ),
    (
        phrase("빌려 간 주식", "Shares on loan"),
        &["대차 잔고율", "대차 잔고", "대차거래"],
        &[
            "stock lending",
            "lending balance",
            "securities lending",
            "borrowed shares",
        ],
    ),
];

/// The other names of what is called that on the page. Who sees it in English may still look for
/// it in Korean.
pub fn others(name: &str) -> Vec<&'static str> {
    let all = OTHERS.iter().filter(|(own, ..)| own.get() == name);
    let all = all.flat_map(|(own, korean, english)| {
        let (first, own) = match is_english() {
            true => (*english, Some(own.korean)),
            false => (*korean, None),
        };
        let rest = own.into_iter().chain(korean.iter().copied());
        let rest = rest.filter(|_| is_english());
        first.iter().copied().chain(rest).collect::<Vec<_>>()
    });
    all.collect()
}

#[cfg(test)]
pub fn known() -> impl Iterator<Item = &'static str> {
    let all = OTHERS.iter().map(|(own, ..)| *own).chain(WELL_KNOWN);
    all.map(Phrase::get)
}
