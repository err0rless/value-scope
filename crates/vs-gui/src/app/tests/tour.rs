//! Everything that can be on the screen, for what has to be true everywhere.

use super::*;

/// What it is, in which world, and how to get there.
pub type Stop = (&'static str, World, &'static str);

/// Made for the smallest window, where some of it has to be scrolled to.
pub const TOUR: &[Stop] = &[
    ("home", World::Sample, "page 홈"),
    ("the end of home", World::Sample, "page 홈; scroll -99"),
    (
        "an indicator under the pointer",
        World::Sample,
        "page 홈; hover S&P 500 $652.10; rest",
    ),
    (
        "home while no market trades",
        World::Sample,
        "page 홈; markets closed",
    ),
    (
        "rates of several days",
        World::Sample,
        "page 시장; markets closed",
    ),
    (
        "home before the first price",
        World::Empty,
        "page 홈; markets awaited",
    ),
    (
        "home with a stock that is pulled",
        World::Sample,
        "page 홈; scroll -99; pull 50 엔비디아 관심 종목; rest",
    ),
    (
        "home with a country that is pulled",
        World::Sample,
        "page 홈; scroll -99; pull 90 미국 순서 바꾸기; rest",
    ),
    ("home in live mode", World::Live, "page 홈"),
    ("home without anything", World::Empty, "page 홈"),
    ("home without a connection", World::Broken, "page 홈"),
    ("the strangest home", World::Extreme, "page 홈"),
    ("its strange end", World::Extreme, "page 홈; scroll -99"),
    ("the account", World::Sample, "page 계좌"),
    (
        "the end of the account",
        World::Sample,
        "page 계좌; scroll -99",
    ),
    (
        "the account in dollars",
        World::Sample,
        "page 계좌; click 달러로 보기; rest",
    ),
    (
        "a question about a sentence",
        World::Sample,
        "detail NVDA; enter 주주환원 AI에 물어보기; rest",
    ),
    (
        "every figure",
        World::Sample,
        "detail NVDA; scroll -38; rest",
    ),
    (
        "every figure by quarter",
        World::Sample,
        "detail 005930; scroll -46; click 분기; rest; scroll -99; rest",
    ),
    (
        "the search for a figure",
        World::Sample,
        "detail NVDA; key G; rest",
    ),
    (
        "figures that are searched for",
        World::Sample,
        "detail 005930; key G; rest; text 배당; rest",
    ),
    (
        "what the user gets among the figures",
        World::Sample,
        "detail AAPL; key G; rest; text 내 배당; rest",
    ),
    (
        "figures that nobody tells",
        World::Sample,
        "detail NVDA; loses NVDA; key G; rest; text 배당; rest",
    ),
    (
        "a search for a figure without a result",
        World::Sample,
        "detail NVDA; key G; rest; text qqqq; rest",
    ),
    (
        "strange figures that are searched for",
        World::Extreme,
        "detail NVDA; key G; rest; text 시가총액; rest",
    ),
    (
        "a search before anything is there",
        World::Empty,
        "detail NVDA; key G; rest",
    ),
    (
        "a figure that was found",
        World::Sample,
        "detail NVDA; key G; rest; text roic; rest; key Enter; run 45",
    ),
    (
        "a part of the page that was found",
        World::Sample,
        "detail 005930; key G; rest; text 공매도; rest; key Enter; run 45",
    ),
    (
        "years of everything",
        World::Sample,
        "page 계좌; click 3년; rest",
    ),
    (
        "a holding that is pulled",
        World::Sample,
        "page 계좌; scroll -99; pull 60 애플 상세 보기; rest",
    ),
    (
        "a country that is pulled",
        World::Sample,
        "page 계좌; scroll -99; pull 60 미국 순서 바꾸기; rest",
    ),
    (
        "holdings in another order",
        World::Sample,
        "page 계좌; scroll -99; pull 46 애플 상세 보기; drop; pull 130 미국 순서 바꾸기; drop; rest; \
         hover 국내 순서 바꾸기; rest; run 60",
    ),
    (
        "a part of the assets",
        World::Sample,
        "page 계좌; hover 미국 주식; rest; run 60",
    ),
    (
        "a day of the assets",
        World::Sample,
        "page 계좌; hover 총 자산이 걸어온 길; rest",
    ),
    ("income", World::Sample, "income"),
    ("the end of the income", World::Sample, "income; scroll -99"),
    (
        "income by years and in dollars",
        World::Sample,
        "income; click 달러로 보기; rest; click 연도별로 보기; rest",
    ),
    (
        "a month of income",
        World::Sample,
        "income; move 200 300; rest",
    ),
    (
        "everything that has come",
        World::Sample,
        "income; enter 받은 내역 모두 보기; rest; scroll -6; rest",
    ),
    (
        "income without any taxes",
        World::Sample,
        "income; receives untaxed; enter 받은 내역 모두 보기; rest; scroll -6; rest",
    ),
    (
        "income that nobody knows all of",
        World::Sample,
        "income; receives partly; scroll -99; rest",
    ),
    ("no income yet", World::Sample, "income; receives none"),
    (
        "income that nobody can tell",
        World::Sample,
        "income; receives failed",
    ),
    (
        "income for somebody without stocks",
        World::Sample,
        "without stocks; income",
    ),
    (
        "income that is still worked out",
        World::Sample,
        "income; receives coming",
    ),
    ("income on its way", World::Sample, "stall; income"),
    ("income with real money", World::Live, "income"),
    (
        "income of an account on its way",
        World::Empty,
        "markets awaited; income",
    ),
    ("endless income", World::Extreme, "income"),
    (
        "all of the endless income",
        World::Extreme,
        "income; enter 받은 내역 모두 보기; rest; scroll -40; rest",
    ),
    ("an account with real money", World::Live, "page 계좌"),
    (
        "an account on its way",
        World::Empty,
        "page 계좌; markets awaited",
    ),
    ("no account", World::Empty, "page 계좌"),
    ("no way to the account", World::Broken, "page 계좌"),
    ("an endless account", World::Extreme, "page 계좌"),
    ("a stock that is held", World::Sample, "open AAPL"),
    ("its middle", World::Sample, "open AAPL; scroll -10"),
    ("its end", World::Sample, "open AAPL; scroll -99"),
    ("a stock that is not held", World::Sample, "open NVDA"),
    ("a Korean stock", World::Sample, "open 005930; scroll -12"),
    (
        "the crosshair",
        World::Sample,
        "open NVDA; move 300 330; rest",
    ),
    (
        "the last years of a price",
        World::Sample,
        "open NVDA; click 3년, 종가; rest; move 300 260; rest",
    ),
    (
        "the same in a large chart",
        World::Sample,
        "open NVDA; click 차트 크게 보기; rest; click 3년, 종가; rest",
    ),
    (
        "a figure and what it means",
        World::Sample,
        "open NVDA; hover PER; rest; run 60",
    ),
    (
        "another one on an earlier day",
        World::Sample,
        "open NVDA; click PBR; rest; move 860 300; rest",
    ),
    (
        "the years of a figure",
        World::Sample,
        "open NVDA; scroll -6; hover ROE; rest; run 60",
    ),
    (
        "how a company grows",
        World::Sample,
        "open NVDA; scroll -6; hover 순이익 성장; rest; run 60",
    ),
    (
        "a large chart",
        World::Sample,
        "open NVDA; click 차트 크게 보기; rest",
    ),
    (
        "all orders in the book",
        World::Sample,
        "trade NVDA; click 호가 모두 보기; rest",
    ),
    (
        "the averages to choose from",
        World::Sample,
        "open NVDA; click 이동평균선 고르기; rest",
    ),
    (
        "all filings of a stock",
        World::Sample,
        "open NVDA; enter 모든 공시와 공지 보기; rest",
    ),
    ("a fund", World::Sample, "open NVDA; fund NVDA; rest"),
    (
        "what a fund pays",
        World::Sample,
        "open NVDA; pays NVDA 5 1; rest",
    ),
    (
        "what a fund has paid",
        World::Sample,
        "open NVDA; pays NVDA 5 1; scroll -99; rest",
    ),
    (
        "all that a fund has paid",
        World::Sample,
        "open NVDA; pays NVDA 5 1; enter 지난 분배금 모두 보기; rest",
    ),
    ("a stock without anything", World::Empty, "open NVDA"),
    ("a stock without a connection", World::Broken, "open NVDA"),
    ("the strangest stock", World::Extreme, "open NVDA"),
    (
        "the end of the strangest stock",
        World::Extreme,
        "open NVDA; scroll -99",
    ),
    ("a stock for real money", World::Live, "open NVDA"),
    ("a stock one level deeper", World::Sample, "detail NVDA"),
    (
        "others in the same business",
        World::Sample,
        "detail NVDA; scroll -24",
    ),
    (
        "what is borrowed of a Korean stock",
        World::Sample,
        "detail 005930; scroll -99",
    ),
    (
        "what a stock pays",
        World::Sample,
        "detail KO; scroll -13; rest",
    ),
    (
        "what a Korean stock pays",
        World::Sample,
        "detail 005930; scroll -13; rest",
    ),
    (
        "every payment of a stock",
        World::Sample,
        "detail KO; enter 지난 배당 모두 보기; rest",
    ),
    (
        "every payment of a Korean stock",
        World::Sample,
        "detail 005930; enter 지난 배당 모두 보기; rest",
    ),
    (
        "what a stock pays without a key",
        World::Sample,
        "detail KO; dividends keyless KO; scroll -13; rest",
    ),
    (
        "a stock that pays no more",
        World::Sample,
        "detail KO; dividends stopped KO; scroll -13; rest",
    ),
    (
        "a stock that has paid much more once",
        World::Sample,
        "detail KO; dividends once KO; scroll -13; rest",
    ),
    (
        "every month of a stock",
        World::Sample,
        "detail KO; dividends monthly KO; enter 지난 배당 모두 보기; rest",
    ),
    (
        "a stock that has never paid",
        World::Sample,
        "detail NVDA; loses NVDA; scroll -13; rest",
    ),
    (
        "payments on their way",
        World::Sample,
        "stall; detail KO; scroll -13",
    ),
    (
        "the strangest payments",
        World::Extreme,
        "detail KO; scroll -13; rest",
    ),
    (
        "all of the strangest payments",
        World::Extreme,
        "detail KO; enter 지난 배당 모두 보기; rest",
    ),
    (
        "how a company grows in quarters",
        World::Sample,
        "detail NVDA; click 성장,; rest; click 분기; rest",
    ),
    (
        "what a company owes and has",
        World::Sample,
        "detail 005930; click 재무 안전,; rest",
    ),
    (
        "a figure below a sentence",
        World::Sample,
        "detail NVDA; gone; focus PER 20.88배; rest",
    ),
    (
        "the lines of business to choose from",
        World::Sample,
        "detail NVDA; enter 업종 고르기; rest",
    ),
    (
        "a company that loses money and pays nothing",
        World::Sample,
        "detail NVDA; loses NVDA; click 주주환원,; rest",
    ),
    (
        "what is compared of a loss",
        World::Sample,
        "detail NVDA; loses NVDA; enter PER 적자, ; rest",
    ),
    (
        "a fund one level deeper",
        World::Sample,
        "detail NVDA; pays NVDA 5 1; rest",
    ),
    (
        "others that are still on their way",
        World::Sample,
        "detail NVDA; companies awaited; scroll -99",
    ),
    (
        "others that nobody can tell",
        World::Sample,
        "detail 005930; companies failed 005930; scroll -99",
    ),
    ("nothing deeper yet", World::Empty, "detail 005930"),
    (
        "nothing deeper without a connection",
        World::Broken,
        "detail 005930",
    ),
    (
        "the strangest stock one level deeper",
        World::Extreme,
        "detail NVDA",
    ),
    (
        "the strangest others",
        World::Extreme,
        "detail 005930; companies strange 005930; scroll -99",
    ),
    ("orders", World::Sample, "page 매매"),
    ("rules", World::Sample, "page 매매; scroll -10"),
    (
        "the end of the orders",
        World::Sample,
        "page 매매; scroll -99",
    ),
    (
        "all about an order",
        World::Sample,
        "page 매매; scroll -99; hover SK하이닉스 매수 주문; rest; run 60",
    ),
    (
        "what a rule has done",
        World::Sample,
        "page 매매; enter 하이닉스 골든크로스 기록; rest; scroll -6",
    ),
    ("orders for real money", World::Live, "page 매매"),
    ("rules for real money", World::Live, "page 매매; scroll -10"),
    (
        "orders in other accounts",
        World::Live,
        "page 매매; elsewhere; rest",
    ),
    ("orders without anything", World::Empty, "page 매매"),
    ("endless orders", World::Extreme, "page 매매"),
    ("the market", World::Sample, "page 시장"),
    (
        "the end of the market",
        World::Sample,
        "page 시장; scroll -99",
    ),
    (
        "a yield",
        World::Sample,
        "page 시장; enter 미국 국채 10년 4.14%; rest",
    ),
    (
        "a yield curve",
        World::Sample,
        "page 시장; enter 미국 국채 10년 4.14%; rest; click 금리 곡선; rest",
    ),
    (
        "an exchange rate",
        World::Sample,
        "page 시장; enter 달러/원; rest",
    ),
    (
        "a statistic",
        World::Sample,
        "page 시장; enter 미국 소비자물가; rest",
    ),
    ("the market in live mode", World::Live, "page 시장"),
    ("the market without anything", World::Empty, "page 시장"),
    (
        "the market without a connection",
        World::Broken,
        "page 시장",
    ),
    ("the strangest market", World::Extreme, "page 시장"),
    (
        "a strange yield",
        World::Extreme,
        "page 시장; enter 미국 국채 5년; rest",
    ),
    (
        "stocks by conditions",
        World::Sample,
        "page 시장; click 종목 찾기; rest",
    ),
    (
        "stocks that meet ready-made conditions",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 싸고 잘 버는 회사; rest",
    ),
    (
        "the end of what was found",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 현금을 잘 버는 회사; rest; scroll -99",
    ),
    (
        "the end of the conditions",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 꾸준히 크는 회사; rest; move 900 400; wheel -30; rest",
    ),
    (
        "a stock that was found",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 흑자로 돌아선 회사; rest; move 300 390; rest; run 60",
    ),
    (
        "an exact limit",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 싸고 잘 버는 회사; rest; click 시가총액 숫자로 적기; rest; text 2조 5,000억; rest",
    ),
    (
        "a figure to look for",
        World::Sample,
        "page 시장; click 종목 찾기; rest; hover EV/EBITDA 조건; rest; run 60",
    ),
    (
        "the head of a figure",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click ROE 높은 순; rest; run 60",
    ),
    (
        "a figure that Korean companies don't have",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click FCF 수익률 조건; rest; focus FCF 수익률 최소; key ArrowRight; rest",
    ),
    (
        "Korean companies by such a figure",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 현금을 잘 버는 회사; rest; click 국내 종목만; rest",
    ),
    (
        "conditions that no stock meets",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 싸고 잘 버는 회사; rest; click PER 숫자로 적기; rest; text 0.01; key Enter; rest",
    ),
    (
        "a way back to own conditions",
        World::Sample,
        "page 시장; click 종목 찾기; rest; click 흑자 전환 조건; rest; click 빠르게 크는 회사; rest",
    ),
    (
        "a wish on its way",
        World::Sample,
        "page 시장; click 종목 찾기; rest; think; focus 찾는 조건을 말로 적기; text PER 15 아래인데 매출이 20% 넘게 크는 회사; key Enter; rest",
    ),
    (
        "a wish that became conditions",
        World::Sample,
        "page 시장; click 종목 찾기; rest; focus 찾는 조건을 말로 적기; text PER 15 아래인데 매출이 20% 넘게 크는 회사; key Enter; rest",
    ),
    (
        "a wish that failed",
        World::Sample,
        "page 시장; click 종목 찾기; rest; think; focus 찾는 조건을 말로 적기; text 좋은 회사; key Enter; failed 9 screen 좋은 회사; rest",
    ),
    (
        "stocks by conditions in live mode",
        World::Live,
        "page 시장; click 종목 찾기; rest; click 빚 적은 배당주; rest",
    ),
    (
        "no figures of Korean companies",
        World::Live,
        "page 시장; click 종목 찾기; rest; figures without Korea",
    ),
    (
        "only Korean companies without their figures",
        World::Live,
        "page 시장; click 종목 찾기; rest; figures without Korea; click 국내 종목만; rest",
    ),
    (
        "figures from before",
        World::Live,
        "page 시장; click 종목 찾기; rest; figures stale",
    ),
    (
        "figures on their way",
        World::Empty,
        "page 시장; click 종목 찾기; rest; figures loading",
    ),
    (
        "some of the figures",
        World::Empty,
        "page 시장; click 종목 찾기; rest; figures partial",
    ),
    (
        "no figures at all",
        World::Empty,
        "page 시장; click 종목 찾기; rest; figures failed",
    ),
    (
        "no figures without a connection",
        World::Broken,
        "page 시장; click 종목 찾기; rest",
    ),
    (
        "the strangest figures",
        World::Extreme,
        "page 시장; click 종목 찾기; rest",
    ),
    (
        "strange figures and what they mean",
        World::Extreme,
        "page 시장; click 종목 찾기; rest; click 빠르게 크는 회사; rest; scroll -9; move 300 500; rest; run 60",
    ),
    ("news", World::Sample, "page 뉴스"),
    (
        "the headline under the pointer",
        World::Sample,
        "page 뉴스; hover [예시] 한국은행, 기준금리 동결… 물가 흐름 지켜보기로; rest",
    ),
    (
        "how important the news about a theme are",
        World::Sample,
        "page 뉴스; hover 무역, 기사 8건; rest; run 60",
    ),
    (
        "the end of the news",
        World::Sample,
        "page 뉴스; scroll -99",
    ),
    (
        "all news about a theme",
        World::Sample,
        "page 뉴스; click 무역 뉴스 모두 보기; rest",
    ),
    (
        "the only news about a theme",
        World::Sample,
        "page 뉴스; click 환율, 기사 1건; rest",
    ),
    (
        "news about fields",
        World::Sample,
        "page 뉴스; click 분야별; rest",
    ),
    (
        "a field without any news",
        World::Sample,
        "page 뉴스; click 분야별; rest; click 반도체, 기사 7건; rest; news market",
    ),
    (
        "no news about fields",
        World::Sample,
        "news market; page 뉴스; click 분야별; rest",
    ),
    (
        "news about stocks",
        World::Sample,
        "page 뉴스; click 종목별; rest",
    ),
    (
        "their end",
        World::Sample,
        "page 뉴스; click 종목별; rest; scroll -99",
    ),
    (
        "stocks that have no line",
        World::Sample,
        "page 뉴스; click 종목별; rest; click 다른 종목 4개 보기; rest",
    ),
    (
        "all news about a stock",
        World::Sample,
        "page 뉴스; click 종목별; rest; click 삼성전자, 보유; rest",
    ),
    (
        "news for somebody without stocks",
        World::Sample,
        "without stocks; page 뉴스; click 종목별; rest",
    ),
    ("a single article", World::Sample, "news one; page 뉴스"),
    (
        "news from before the connection was lost",
        World::Sample,
        "news lost; page 뉴스",
    ),
    ("no news", World::Empty, "page 뉴스"),
    ("no connection for news", World::Broken, "page 뉴스"),
    ("endless news", World::Extreme, "page 뉴스"),
    (
        "the end of endless news",
        World::Extreme,
        "page 뉴스; click 분야별; rest; scroll -99",
    ),
    (
        "endless stocks in the news",
        World::Extreme,
        "page 뉴스; click 종목별; rest; click 다른 종목 83개 보기; rest",
    ),
    ("settings", World::Sample, "page 설정"),
    (
        "the middle of the settings",
        World::Sample,
        "page 설정; scroll -8",
    ),
    (
        "the end of the settings",
        World::Sample,
        "page 설정; scroll -99",
    ),
    (
        "what is kept where",
        World::Sample,
        "page 설정; enter 저장과 전송 안내; rest",
    ),
    ("settings of an account", World::Live, "page 설정"),
    ("settings with problems", World::Broken, "page 설정"),
    (
        "the models of an assistant",
        World::Sample,
        "page 설정; enter AI 모델 고르기; rest",
    ),
    (
        "the many models of another one",
        World::Sample,
        "page 설정; enter Codex; rest; enter AI 모델 고르기; rest",
    ),
    (
        "assistants with problems",
        World::Broken,
        "page 설정; enter Codex; scroll -99",
    ),
    ("the search", World::Sample, "page 홈; key ctrl+K; rest"),
    (
        "a stock that is searched for",
        World::Sample,
        "page 홈; key ctrl+K; rest; text 애플; rest",
    ),
    (
        "a search without a result",
        World::Sample,
        "page 홈; key ctrl+K; rest; text qqqq; rest",
    ),
    (
        "what paper trading is",
        World::Sample,
        "page 홈; click 거래 방식: 모의투자; rest",
    ),
    (
        "what live trading is",
        World::Live,
        "page 홈; click 거래 방식: 실거래; rest",
    ),
    (
        "paper mode while something with real money goes on",
        World::Live,
        "page 홈; click 거래 방식: 실거래; rest; click 모의투자로 돌아가기; rest",
    ),
    (
        "what live trading is with several accounts",
        World::Live,
        "page 홈; elsewhere; click 거래 방식: 실거래; rest",
    ),
    (
        "a ticket",
        World::Sample,
        "trade NVDA; click 주문 가능 금액의 10%; rest; click 주문 확인; rest",
    ),
    (
        "a ticket to sell",
        World::Sample,
        "trade AAPL; click 매도; rest; click 보유 수량의 50%; rest; click 주문 확인; rest",
    ),
    (
        "a ticket for real money",
        World::Live,
        "trade NVDA; click 주문 가능 금액의 10%; rest; click 주문 확인; rest",
    ),
    (
        "a ticket that is blocked",
        World::Live,
        "trade NVDA; tickets blocked; click 주문 가능 금액의 10%; rest; click 주문 확인; rest",
    ),
    (
        "a ticket that is over",
        World::Live,
        "trade NVDA; tickets over; click 주문 가능 금액의 10%; rest; click 주문 확인; rest",
    ),
    (
        "an order for an amount",
        World::Live,
        "trade NVDA; click 금액으로 주문; rest; click 주문 가능 금액의 25%; rest",
    ),
    (
        "a new rule",
        World::Sample,
        "page 매매; enter 규칙 만들기; rest",
    ),
    (
        "the stocks for a rule",
        World::Sample,
        "page 매매; enter 규칙 만들기; rest; click 규칙의 종목; rest",
    ),
    (
        "a new rule for real money",
        World::Live,
        "page 매매; enter 규칙 만들기; rest",
    ),
    (
        "a rule to confirm",
        World::Live,
        "page 매매; enter 규칙 만들기; rest; click 다음: 실거래 규칙 확인; rest",
    ),
    (
        "a rule that goes on",
        World::Live,
        "page 매매; enter 애플 손절·익절 일시 정지; rest; enter 애플 손절·익절 다시 시작; rest",
    ),
    (
        "the end of a rule",
        World::Live,
        "page 매매; enter 애플 손절·익절 삭제; rest",
    ),
    (
        "an answer about a company",
        World::Sample,
        "open NVDA; answer 9 company NVDA; read company NVDA; run 400",
    ),
    (
        "another model for the next answer",
        World::Sample,
        "open NVDA; answer 9 company NVDA; read company NVDA; run 400; click AI 모델 고르기; rest; click Opus 5.6; rest; click AI 모델 고르기; rest",
    ),
    (
        "the longest answer",
        World::Sample,
        "open NVDA; endless 9 company NVDA; read company NVDA; run 400",
    ),
    (
        "the end of an answer",
        World::Sample,
        "open NVDA; answer 9 company NVDA; read company NVDA; move 300 400; wheel -4; rest",
    ),
    (
        "a summary on its way",
        World::Sample,
        "open NVDA; working 9 filing NVDA 1; read filing NVDA 1",
    ),
    (
        "a summary that failed",
        World::Sample,
        "open NVDA; failed 9 filing NVDA 1; read filing NVDA 1; run 400",
    ),
    (
        "a briefing",
        World::Sample,
        "page 뉴스; answer 9 briefing; read briefing; run 400",
    ),
    (
        "questions",
        World::Sample,
        "open NVDA; answer 9 company NVDA; key ctrl+J; rest",
    ),
    (
        "a question on its way",
        World::Sample,
        "open NVDA; working 9 ask NVDA 이유?; read ask NVDA 이유?",
    ),
    (
        "an answer to a question",
        World::Sample,
        "open NVDA; answer 9 ask NVDA 이유?; read ask NVDA 이유?; rest",
    ),
    (
        "messages",
        World::Sample,
        "page 홈; say 주문했습니다/엔비디아 1주 매수; say !연결할 수 없습니다/잠시 뒤 다시 시도합니다.; rest",
    ),
    (
        "an answer that is ready",
        World::Sample,
        "page 홈; answer 9 company NVDA; rest",
    ),
];

/// Where something is on its way, so that a light passes over its place until it arrives.
pub const WAITING: [&str; 17] = [
    "a question on its way",
    "a search before anything is there",
    "a stock without anything",
    "a summary on its way",
    "a wish on its way",
    "an account on its way",
    "endless income",
    "figures on their way",
    "home before the first price",
    "income of an account on its way",
    "income on its way",
    "income that is still worked out",
    "nothing deeper yet",
    "orders without anything",
    "others that are still on their way",
    "payments on their way",
    "the market without anything",
];

/// Visits all of it with these choices, several at the same time. `look` is given the name of the
/// stop, and the screen if the system can draw. It returns what is wrong.
pub fn tour(
    choices: Choices,
    size: [f32; 2],
    needs_screen: bool,
    look: impl Fn(&str, &mut Hand, Option<&Screen>) -> Vec<String> + Sync,
) {
    const THREADS: usize = 6;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let found = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                while let Some((name, world, script)) =
                    TOUR.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let screen = match needs_screen {
                        true => Screen::new(size.map(|n| n as u32)),
                        false => None,
                    };
                    let mut hand = Hand::with(*world, size, 1.0, screen.as_ref());
                    if choices != Choices::default() {
                        hand.arrange(choices.clone());
                    }
                    hand.play(script);
                    let wrong = look(name, &mut hand, screen.as_ref());
                    let wrong = wrong.into_iter().map(|text| format!("{name}: {text}"));
                    found.lock().unwrap().extend(wrong);
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    found.sort();
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}
