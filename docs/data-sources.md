# Data sources

| Data | Source | Key |
| --- | --- | --- |
| Quotes, charts, order book, rankings, indices, holdings, orders | [Toss Securities Open API](https://developers.tossinvest.com) | Client id and secret of the user, and their public IP address on the list of allowed ones |
| Korean filings and financial statements | [OpenDART](https://opendart.fss.or.kr) | Free key of the user |
| American filings and financial statements | [SEC EDGAR](https://www.sec.gov/search-filings/edgar-application-programming-interfaces) | None |
| What American stocks and ETFs pay, payment by payment | [Tiingo](https://www.tiingo.com/documentation/end-of-day) | Free token of the user |
| Exchange rates by day | [European Central Bank](https://data.ecb.europa.eu) | None |
| Exchange rates by the minute | [Coinbase](https://docs.cdp.coinbase.com/coinbase-app/track-apis/exchange-rates) | None |
| American yields | [US Treasury](https://home.treasury.gov) | None |
| American policy rate | [New York Fed](https://markets.newyorkfed.org) | None |
| VIX | [Cboe](https://www.cboe.com/tradable_products/vix/vix_historical_data/) | None |
| American inflation and unemployment | [Bureau of Labor Statistics](https://www.bls.gov/developers/) | None |
| Economic news | RSS of Yonhap News, Hankyung, Maeil Business Newspaper, the Bank of Korea, the Federal Reserve and the Bureau of Economic Analysis | None |
| News about a stock or a field of business | RSS search of Google News | None |
| New versions of the app | [Releases on GitHub](https://github.com/err0rless/value-scope/releases) | None |

`docs/toss/` is a local copy of the API documents and isn't in the repository. If it is there, the tests compare every order and rule that they send with the schemas in it. Otherwise they say so and go on. Get it with:

```sh
mkdir -p docs/toss && cd docs/toss
for f in overview.md faq.md latest/openapi.json latest/asyncapi.json; do
    curl -sSo "$(tr / _ <<<"$f")" "https://openapi.tossinvest.com/openapi-docs/$f"
done
```

## Figures

- Ratios with earnings use the last four quarters: this year so far, plus the last business year, minus the same part of it. EBITDA is operating income plus depreciation as reported. If a company doesn't report depreciation, it stays empty and a note says so. Nothing is estimated.
- A company may tell earlier periods anew and count them in another way, for example without a business that it has given away. So `Series` in `sec.rs` keeps what each filing said, and only adds and subtracts what is counted in the same way (`Series::together`). If this year is only there in the new way and the rest of last year only in the old one, the four quarters mix both, and a note says so until the next annual report. A single quarter that would have to be worked out from both is unknown. What a proxy statement says about income is left out, as it is rounded.
- Earlier PER, PBR, EV/EBITDA and dividend yields use what was known on that day: a report counts from 45 days after the last day it covers. The number of shares is the one of that time, as after later splits, and the price is the one of the daily candles, which are as after splits, too. If the number of shares jumps in a way that no split explains, the history starts after that. OpenDART only gives business years and no number of shares, so Korean history uses the shares of today. Where a report leaves out what is borrowed, the cash, the depreciation or the dividend, the one before it counts for up to a year.
- An ETF files no statements that the SEC collects as data, and Toss tells no dividends, so `fund.rs` reads the payments of thirty years from the daily prices of Tiingo, whenever an ETF is opened. Payments are as after later splits. The yield is what one share got within a year, before taxes, against the price. Payment days move by some days a year, so `Payouts::year` looks back 385 days and drops what comes again: after 330 days, and after 360 if there are more than seven payments, as from a fund that pays each month. A fund with less than a year of history has no yield. Korean ETFs have no source yet.
- How many shares there are today comes from Toss, which is asked again every hour, as the app may run for weeks. It counts each kind of shares for itself. So the two of Berkshire are added, with one A share as 1,500 of B, and a preferred share from Korea has no market value and no PER of its own: a note leads to the ordinary one. If a company tells more than six times the shares of Toss, either it has made a slip or several have been made one since then, so the market value is unknown.
- The first filing after a split tells the shares and dividends of earlier periods anew, and that is what an American split is known by (`Book::count_anew`), even a small one such as three for two. Where no filing tells both, a jump by one of the usual factors counts as a split. For earlier prices the basic average counts, as nothing dilutes in a year with a loss and the other one jumps once there is a profit.
- Up to five years of daily candles are read once a day, for the open stock after its chart is there, and for the funds and what is held one by one when nothing else is due.
- Each year and quarter has the balance sheet of its last day. Korean reports give quarters of this year only. What a page for people leaves out, such as the debt between two annual reports of ASML, is unknown and never zero; for earlier prices the debt of the report before it counts.
- Cash includes short-term investments, as far as the balance sheet names them under a known name. Otherwise a note says so.
- Dividends and own shares bought are zero only if there is a statement of cash flows without such a line and nothing else hints at them. That goes for each part of the four quarters, as some pay or buy once a year only. Interest paid stands in for an interest expense that isn't told.
- Most large Korean companies only show depreciation in the notes. `xbrl.rs` reads it from the XBRL file of the last annual and the last quarterly report. Older years often lack it.
- Business years of Korean companies are taken to end in December.
- A Korean company that doesn't report in won has no ratios, as the price is in won, and the page says why. Its filings are there.
- OpenDART only offers TLS with an RSA key exchange, which rustls refuses, so `vs-data` uses the TLS of the system (`libssl-dev` on Linux).
- OpenDART takes about nine requests per company, and the SEC one of up to 5 MB. Results are kept for 12 hours in `cache/`.
- If a request fails that only adds detail, the page shows the rest with a note (`Statements::lack`). Such a result is never in a file, and everything that is missing is asked for again after ten minutes, whether the price moves or not.
- With a sample price, the ratios are samples, too: a made-up price on real earnings would look real and be wrong.
- The collection of the SEC (`companyfacts`) can lack reports: it had none of Citigroup for all of 2026, although each was filed. So the list of filings is compared with it, and up to four newer reports are read from their own XBRL file (`…_htm.xml`, about 1 MB each on the way) on `www.sec.gov`. If that fails, a note says which report is missing, and it is tried again within the hour.
- Banks file dozens of prospectuses for notes every day. Only the newest five are listed, or nothing else would be.
- The SEC allows ten requests a second. `http.rs` lets all of them start one after another, 110 milliseconds apart, whoever asks.
- The SEC knows companies by number. `ciks.tsv` has about 2,700 of them, from Wikidata, an open list of the S&P 500 and the SEC itself. Before a number is used, the SEC is asked whether the ticker still belongs to it. The rest comes from a list on `www.sec.gov`, which needs the contact address. That list is the newer one, so its number counts where the two differ. If the company of the old number isn't traded any more and both have signed a paper in the last years, what it told and filed is added, as with Exxon and its holding company (`Submissions::follows`, `Facts::follow`).
- Without a contact address some of this is missing, so those figures have a file of their own (`-short`), and a new address counts at once.
- Companies from abroad (those with a 20-F or 40-F) tell the SEC the numbers of a year only. Their quarters stand in what they publish with a 6-K, in tables made for people. `quarterly.rs` reads these: the heading above each column says which period and which money it is about, and the names of the lines are in `NAMES`. ASML files pictures of its tables and keeps the same words in white below them, which are read too. `sec.rs` then sets everything against the last annual report (`Book::tell`): periods must end a multiple of three months after the business year, sales must be of the same size, and numbers without a unit get the one that fits. What the SEC has as data always wins. Up to 40 filings of the last 16 months are looked at the first time, until eight quarters are known or one of them can't be had, which leaves the rest for the next time; what was read is kept per filing (`cache/sec-told-…`), so later only new ones are. This needs the contact address. Debt, and whatever else a release leaves out, stays that of the last annual report, and a note says so.
- A company whose quarters can't be read falls back to its halves or to the last year, and a note says that too. Raise `quarterly::VERSION` when the reader learns something, or filings already read stay as they are.
- Companies from abroad report in their own currency, often under IFRS names (`ALIASES` in `sec.rs`). Their figures become dollars at the rate of today, one for all years, so that growth stays the one they tell. What earlier prices are measured against uses the average rate of the month, from the European Central Bank. It has none for the Taiwan dollar, so there is no such history for TSMC, and a note says so.
- A depositary share may stand for several shares. The ratio comes from the annual report, or from `RECEIPTS` where only its text tells. Without it there is no market value and nothing per share.
- Most of them file figures for machines once a year only, so their ratios use the last business year. Shell and Arm also file quarters.

## Dividends

`vs-core/src/dividends.rs` works out what a list of payments says: `Payouts::years`, `record`, `announced` and `last_time`.

- **America**: each payment with its ex-dividend day comes from Tiingo, when `상세` of a stock is opened (`Command::LoadPayouts`). Some dividends from abroad are there twice, a day or a weekend apart and one of them without a tax, so only the later one counts. Tiingo tells nothing in advance, so the next payment is only looked up a year before (`last_time`), and the screen has to say so.
- **Korea**: `dart/payouts.rs` reads the announcements `현금ㆍ현물배당결정` of three years, with the record day and the day of payment. Each is kept in `cache/dart-decision-…`. A correction takes the place of the first one. The sums of six years come from two calls of `alotMatter`, which also tells the face value: when it falls, the share was split. If the last report since then tells it as well, a split of this year counts at once (`Shares::go_on`). What December brings is decided in spring, so until the middle of April a year with fewer payments than the one before isn't over. For the same reason the last twelve months end with the last payment that has been decided, unless the next one should have come long ago (`quiet_since`). Codes that don't end in 0 are preferred shares and get what those get.
- Without a token or for the years before, `Figures::dividend_per_share` tells what the reports say for each business year, as after later splits. It is unknown where a jump in the number of shares has no explanation.
- Years are compared by `PaidYear::usual`. It leaves out a payment that is far above those around it and doesn't come again (`is_single`), and evens out a payment day that slips from December to January. Dividends of companies from abroad are in dollars of their day, so they also move with the exchange rate.
- The dividend yield of a company is what a share got in the last four quarters, if the reports tell it, and otherwise the sum that was paid against the market value.
- **The account** (`Command::LoadIncome`): what has arrived comes from `/api/v1/transactions` of Toss, all pages of the type `DIVIDEND`. It is only in memory and asked for every ten minutes at most. Toss may tell no tax for American dividends, and nothing is worked out in its place. What is owned pays in a year what it paid in the last one: from reports for companies, from announcements for Korean ones, and from Tiingo for American ETFs and for companies whose reports don't say it for a share.

## Figures of all companies

`census.rs` collects what the search by conditions needs, and the comparison with other companies on `상세`, once a day. America starts as soon as the broker is connected, Korea only after somebody has opened one of them, and neither waits for the other. The broker tells all stocks with prices and shares (`Event::Listed`, 200 at a time, at most once a minute), and each new price is put on the figures that are kept. Figures of yesterday show at once while new ones are on the way.

- **America** (`sec/all.rs`): a frame of the SEC holds one figure of everybody for one period. About 290 of them take 45 seconds, seven in a second, as the SEC allows ten. They go through the same `Book` as the figures of a single company, so the rules are the same, with these differences: frames have no sums since new year, so cash flow and depreciation are those of the last business year. Dividends are what a share got in four quarters. Only figures in dollars are asked for, so many companies from abroad are missing. A company that got a new number, as Exxon did with its holding company, takes what it told under the old one (`succeed`), if both told the same profit for some period. Some figures are late: several utilities, which file together with their subsidiaries, and Citigroup end two or three quarters earlier there. So the page of a stock hands on what it has read itself (`Measured::of`), and that counts for the stock from then on as long as it is at least a quarter newer. Companies from abroad join the others in the same way once somebody has opened them.
- **Korea** (`dart/all.rs`): a request to `fnlttMultiAcnt` holds the main lines of a hundred companies. About 190 of them take half a minute. These lines lack debt, cash, cash flow, depreciation and dividends, so `Metric::is_korean` is false for what needs them. They also count what belongs to other shareholders of subsidiaries, which makes holding companies look cheap. So the owners' part is asked for once per report for each company worth 300 billion won or more, and the part since new year is applied to the twelve months. For smaller ones a note says so.
- Growth compares the last twelve months with the ones before, while the pages of a stock compare business years. So neither is ever set against the other.
- A value that can't be right is unknown: a company that tells more than six times the shares of the broker, or a PER below 0.5. A company that tells no number of shares gets the sum of its classes, which is how Berkshire works.
- Raise the number in `AMERICAN`, `KOREAN` or `OWNED` when more is made of the reports, or what is kept lacks it for a day.

To check everything without the broker: `VS_SEC_CONTACT=… VS_DART_KEY=… VS_STOCKS="KO=70" cargo test -p vs-data real_census -- --ignored --nocapture`.

## Sectors and borrowed shares

`Command::LoadDetail` asks Toss for them when `상세` of a stock is opened (`vs-toss/src/core/detail.rs`). It tells the stocks of a sector but not the sectors of a stock, so the search goes from the widest sectors down into those that have the stock, and what it finds is kept in `sectors.json` for a week. Short sales, purchases on credit and lent shares are told for Korean stocks only, a day late at most, and the last 100 trading days are read. Lent shares come as a number and are set against the shares of today.

## Indicators

- `INDICATORS` in `vs-core` lists all of them. Each one names its source and the day or month it is about.
- Live ones come from Toss: KOSPI, KOSDAQ, Korean government bonds, the dollar in won, and American funds. Toss has no American index and there is no free live source, so funds such as SPY and QQQ stand in for them, and for gold, oil and the like.
- The others are published once a day or month, except for currencies. Rates between two currencies are worked out from their rates for one euro.
- Toss only knows the dollar in won. Every minute the app asks Coinbase for the other currencies, and their change counts from the last daily rate of the European Central Bank before. On a weekend the rate is that of Friday. After ten minutes without an answer the daily rate is shown, with its day.
- Everything goes back five years. Toss gives 200 days at a time, so the years before come after the newest values, once a day and one indicator after the other. The European Central Bank, the Treasury and the New York Fed are asked for the last twelve months, and for the years before once in 25 days, which are kept in `cache/`.
- Where both sides know a value, the live one of Toss is shown, and the history is lengthened with the published one.
- Without a key, the Bureau of Labor Statistics answers 25 questions a day. The app asks one for all three series and their years, twice a day, and keeps the answer in a file, so that starting it again asks nothing. If there is no answer to it, it asks for each series without years, which gives the last three.
- At the start of January the Treasury has nothing about the new year and answers 404. That is no failure.

## News

- Feeds are read every 5 minutes. Google News is searched for the stock on screen every 5 minutes, for holdings every 10, for watched stocks every 15 and for notable ones every 30, with at least 1.5 seconds between two searches. If it refuses, searches stop for 30 minutes. If there is no answer at all, they stop for one, and the same is searched for again. What was found for a stock is forgotten once nobody is interested in it any more.
- Each field of business (`Sector`) is searched every 30 minutes, when no stock is due. An article that only such a search has found stays only if it has a word that matters or more than two publishers.
- `subject.rs` decides what an article is about: the market, a field or a company (`Scope`). A title that starts with a company is about it; one about an index, interest rates or a crisis is about the market. Each list keeps at most 100 articles.
- The same story from several publishers becomes one article. Titles count as the same if they share enough pairs of letters, or the same amounts and some letters.
- Searches contain the names of stocks, so Google can tell which ones the user follows. They contain nothing else about the user.
- In English (`english.rs`) the searches go to the English edition of Google News with the English names, and the feeds are those of Yonhap, the Korea Herald, the Fed, the BEA and the Bank of Korea. As these don't cover the market alone, its seven themes are searched every 15 minutes, too. There, titles count as the same by their words and amounts.
- The importance follows fixed rules in `news.rs`: words, number of publishers, age, and whether the stock is held. Each article shows the reasons.

## Two languages

- Names of stocks come from Toss in both languages. `names.rs` writes the English ones, which are in capitals there, in usual letters. Until the English one is known, the Korean one is shown.
- Toss only names its sectors in Korean, so `lang/en.toml` has the English names (`[sectors]`). A new sector stays Korean until it is added. So do titles of Korean filings that `[filings]` and the tables next to it don't have in every part.
- Files in `cache/` with texts in them have `-en` in their name for English. All others serve both languages.

## Terms

- Data from Toss may only be used for the user's own trading. It must not be passed on to anyone, not even for free. The app has no feature to export or share it.
- Tiingo gives its free plan for personal use only and forbids passing data on to others. So each user has a token of their own. [Its terms](https://www.tiingo.com/tos) forbid the free plan to store anything (1.6), so what stocks and funds pay is never in a file, and it leaves the memory with the page that shows it: `LoadPayouts(None)` and `LoadIncome(None)` say that nobody looks any more, and what an ETF pays is gone once another stock is open. They allow every plan to ask an AI about the data (1.7 b) if its provider doesn't train on it, and make the user responsible for that. So the assistant reads the payments only after the user has confirmed it for that tool (`AiSettings::untrained`), which is off at first. The plan allows 50 requests an hour and 500 tickers a month.
- News shows the title, the publisher and a link. Articles open in the browser, and their full text isn't stored.
- Requests name the app, never the user. The SEC asks for a contact address; it is only sent if the user enters one in the settings, which from then on only say that there is one. Without it, `www.sec.gov` may refuse requests. That refusal is respected, not worked around.
