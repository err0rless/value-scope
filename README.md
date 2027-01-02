<p align="center">
  <img src="docs/images/logo.png" width="112" alt="">
</p>

<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/wordmark-dark.svg">
    <img src="docs/images/wordmark-light.svg" width="200" alt="ValueScope">
  </picture>
</h1>

<p align="center">
  A Windows desktop app that shows your Toss Securities account, Korean and American stocks,<br>
  company figures, filings and news in one place.
</p>

![Home: market indicators, news and the watch list](docs/images/home.png)

![Details of a stock in dark mode](docs/images/detail.png)

![Settings: version, updates and connections](docs/images/settings.png)

The pictures show made-up sample data.

> [!NOTE]
> **Trading is turned off for now.** The app only reads your account. The engine for orders, paper trading and automatic rules is still in the code and tested, see [Trading](#trading).

## Features

- **Account**: holdings, cash in won and dollars, and profit, read from Toss Securities. Amounts can be hidden with one click.
- **Stocks**: charts of up to five years, PER, PBR, EV/EBITDA, dividend yield and other figures, with filings and news next to them.
- **Details**: valuation against the company's own history, growth, profitability, debt and shareholder returns in plain sentences, and a comparison with other companies of the same sector.
- **Stock finder**: search Korean and American companies by conditions such as valuation, growth and margins.
- **Markets**: indices, exchange rates, yields, commodities and economic statistics, each with its source and date.
- **News**: the whole market, fields of business or single stocks. The same story from several publishers is shown once.
- **Assistant** (optional): explains figures, filings and news through your own Claude Code or Codex. You can also point it at a single line of the details and ask about that.
- **Korean and English**, chosen in the settings (`설정` → `언어`).
- **Light and dark** appearance, or the one of Windows.
- **Updates** from inside the app, see [Updates](#updates).

A figure that isn't known is shown as unknown, never guessed, and samples are always marked as such.

## Getting started

Download `value-scope.exe` from the [latest release](https://github.com/err0rless/value-scope/releases/latest). It is a single file for 64-bit Windows, needs no installation and can be anywhere. It isn't signed, so Windows may ask before it starts it for the first time.

### Building it yourself

The app is built in WSL, which needs:

- Rust 1.89 or later, with the Windows target
- Visual Studio C++ tools and the Windows SDK on the Windows side
- `libssl-dev` and `pkg-config` in WSL, for the tests and other Linux builds

```sh
git clone https://github.com/err0rless/value-scope.git
cd value-scope
rustup target add x86_64-pc-windows-msvc
scripts/build-windows.sh
```

The result is a single file, `dist/value-scope.exe`.

### Connections

The app starts without any keys: prices and holdings are samples then, while news and American filings are real. Everything below is entered in the settings of the app (`설정`).

| Connection | What it adds | What you need |
| --- | --- | --- |
| [Toss Securities Open API](https://developers.tossinvest.com) | Your account and live prices | Client id and secret, and your public IP address on its list of allowed ones |
| [OpenDART](https://opendart.fss.or.kr) | Korean filings and financial statements | Free key |
| [SEC EDGAR](https://www.sec.gov/search-filings/edgar-application-programming-interfaces) | The text of American filings, and some figures that are only there | A contact address, which the SEC asks for |
| [Tiingo](https://www.tiingo.com) | Dividends of American stocks and ETFs | Free token |
| Claude Code or Codex | The assistant | The tool installed and signed in |

### Shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl+F` or `Ctrl+K` | Search for a stock |
| `G` | Search for a figure, on the page with the details of a stock (`상세`) |
| `Ctrl+J` | Ask the assistant |
| `Ctrl+,` | Open the settings |
| `Ctrl+H` | Hide or show amounts |
| `Ctrl+R` or `F5` | Refresh |
| `Ctrl+1`, `Ctrl+2`, … | Go to a tab |
| Side buttons of the mouse | Back and forward |

## Updates

The app looks for a new release on GitHub when it starts and every six hours. The top of the settings shows your version and whether there is a newer one.

1. Click `업데이트` (**Update**). Nothing is downloaded before that.
2. The app checks the file against the size and the SHA-256 of the release, and only then puts it in the place of the old one.
3. Click `다시 시작` (**Restart**), or simply open the app the next time.

Your keys and settings stay as they are. The app has to be in a folder that it may write to, so not in `Program Files`. Version 1.0.0 can't update itself yet: download the latest release once and replace the file.

## Privacy

- Keys are kept in Windows Credential Manager, never in files.
- Settings, the watch list and caches stay on your computer, in `%LOCALAPPDATA%\value-scope`.
- The app asks GitHub for new versions. That request contains nothing but the name and the version of the app.
- News searches contain the names of the stocks you follow, so Google News can see those.
- The assistant is off until you choose a tool. Quantities and values of your holdings are only sent to it if you allow that separately. [docs/ai.md](docs/ai.md) lists what is sent.

## Trading

`TRADES` in [`crates/vs-gui/src/main.rs`](crates/vs-gui/src/main.rs) is `false`, and every command that could lead to an order is refused. Setting it to `true` and building again brings trading back **with real money**. Read [docs/trading-safety.md](docs/trading-safety.md) first.

## Development

The app is written in Rust with [egui](https://github.com/emilk/egui).

```sh
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests use a local fake server and never reach a real account.

| Crate | Contents |
| --- | --- |
| `vs-lang` | Puts the English texts of `lang/en.toml` into the code |
| `vs-core` | Shared data types, commands and events |
| `vs-toss` | Toss Securities: account, prices, orders and rules |
| `vs-data` | News, filings, financial figures, indicators and updates |
| `vs-ai` | The assistant |
| `vs-engine` | Joins the sources behind one service |
| `vs-gui` | The window |

More in [architecture](docs/architecture.md), [data sources](docs/data-sources.md), [design](docs/design.md) and [development](docs/development.md).

## Disclaimer

This is a personal project, not affiliated with or endorsed by Toss Securities. Nothing in it is investment advice, and figures may be late or wrong. Data from Toss Securities and Tiingo is for your own use only and must not be passed on. See the [terms of each source](docs/data-sources.md#terms).
