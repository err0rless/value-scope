# Architecture

| Crate | Contents | Depends on |
| --- | --- | --- |
| `vs-lang` | The macros that put the English texts of `lang/en.toml` into the code while it is built | – |
| `vs-core` | Data types, `Command` and `Event`, the `Store`, samples. No network, no clock-driven work | `vs-lang` |
| `vs-toss` | Toss Securities Open API, order checks, paper trading, rules, the credential store | `vs-core` |
| `vs-data` | News, filings (OpenDART, SEC EDGAR), fundamentals and their ratios, published rates and statistics, new versions of the app | `vs-core` |
| `vs-ai` | Explains figures, filings and news with the Claude Code or Codex of the user. Can't reach the broker | `vs-core` |
| `vs-engine` | Joins the three above behind one `Service`: routes commands, merges notices with filings, news with notable stocks, and live indicators with published ones | `vs-core`, `vs-data`, `vs-ai` |
| `vs-gui` | The window. `main.rs` starts the broker and the engine | all |

## How the screen and the engine talk

The screen sends a `Command` with `Service::send` and picks up `Event`s with `Service::poll` once per frame. Both return at once. `Store::apply` keeps what an event says, and the screen only draws the store. Tickets and messages come back from `apply`, as they are for the screen itself.

`vs-data` and `vs-toss` don't know each other. `vs-data` learns names, prices and holdings because the engine shows it the events of the broker. The search by conditions works the same way: `Command::LoadScreening` goes to the broker, which answers with `Event::Listed` for the research, and that answers with `Event::Screening` for the screen.

The engine runs on its own threads and wakes the window with a callback when there are events. The screen never waits for the network, and a slow source never holds up another.

`SampleService` in `vs-core` implements the same trait with made-up data. Tests and pictures of the screen use it.

## Updates

`update.rs` in `vs-data` asks GitHub for the newest release when the app starts and every six hours, and a click in the settings asks at once. Nothing is loaded before the user wants it. Then the new app goes into `value-scope.new` beside the running one and has to have the size and the SHA-256 that GitHub tells for it. After that the running file becomes `value-scope.old` and the new one gets its name, so every start from then on opens it. The next start deletes the old one. If anything fails, the app stays what it was.

The checksum comes from the same place as the file. It shows that nothing was lost or exchanged on the way, and not that the release itself is sound: whoever can publish in the repository can update every copy. Only release builds for Windows do any of this (`UPDATES` in `main.rs`).

## Samples and real data

Everything that shows numbers carries an `Origin`. Without a Toss key, prices, holdings and ratios are samples, while news and SEC filings are real. The screen marks every sample.

## Files

Everything is below `%LOCALAPPDATA%\value-scope` (on Linux `$XDG_DATA_HOME/value-scope`): settings, the watch list, paper orders and rules, caches. The engine has all of them except `window.json`, in which `vs-gui` keeps what the user has chosen for the window itself: light or dark, whether amounts are hidden, and the order of their holdings and of the countries. It is read before the first frame, and a missing or broken one is as if nothing had been chosen. The order of the watch list belongs to the engine like the list itself: the screen shows it at once and sends it with `Command::SortWatched`. `VALUE_SCOPE_DATA` overrides the folder, for tests. Secrets are only in Windows Credential Manager, never in these files.
