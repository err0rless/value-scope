# Data sources

| Data | Source | Key |
| --- | --- | --- |
| Quotes, charts, order book, rankings, indices, holdings, orders | [Toss Securities Open API](https://developers.tossinvest.com) | Client id and secret of the user, and their public IP address on the list of allowed ones |
| Korean filings and financial statements | [OpenDART](https://opendart.fss.or.kr) | Free key of the user |
| American filings and financial statements | [SEC EDGAR](https://www.sec.gov/search-filings/edgar-application-programming-interfaces) | None |
| Economic news | RSS of Yonhap News, Hankyung, Maeil Business Newspaper, the Bank of Korea and the Federal Reserve | None |
| News about a stock | RSS search of Google News | None |

`docs/toss/` is a local copy of the API documents and isn't in the repository. Get it with:

```sh
mkdir -p docs/toss && cd docs/toss
for f in overview.md faq.md latest/openapi.json latest/asyncapi.json; do
    curl -sSo "$(tr / _ <<<"$f")" "https://openapi.tossinvest.com/openapi-docs/$f"
done
```

## Terms

- Data from Toss may only be used for the user's own trading. It must not be passed on to anyone, not even for free. The app has no feature to export or share it.
- News shows the title, the publisher and a link. Articles open in the browser, and their full text isn't stored.
- Requests name the app, never the user. The SEC asks for a contact address; it is only sent if the user enters one in the settings. Without it, `www.sec.gov` may refuse requests. That refusal is respected, not worked around.
