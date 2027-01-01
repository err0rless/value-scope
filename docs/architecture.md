# Architecture

| Crate | Contents | Depends on |
| --- | --- | --- |
| `vs-core` | Data types, `Command` and `Event`, the `Store`, samples. No network, no clock-driven work | – |
| `vs-toss` | Toss Securities Open API, order checks, paper trading, rules, the credential store | `vs-core` |
| `vs-data` | News, filings (OpenDART, SEC EDGAR), fundamentals and their ratios | `vs-core` |
| `vs-gui` | The window, and the engine that joins the two above behind one `Service` | all |

## How the screen and the engine talk

The screen sends a `Command` with `Service::send` and picks up `Event`s with `Service::poll` once per frame. Both return at once. `Store::apply` keeps what an event says, and the screen only draws the store. Tickets and messages come back from `apply`, as they are for the screen itself.

The engine runs on its own threads and wakes the window with a callback when there are events. The screen never waits for the network, and a slow source never holds up another.

`SampleService` in `vs-core` implements the same trait with made-up data. Tests and pictures of the screen use it.

## Samples and real data

Everything that shows numbers carries an `Origin`. Without a Toss key, prices, holdings and ratios are samples, while news and SEC filings are real. The screen marks every sample.

## Files

Everything is below `%LOCALAPPDATA%\value-scope` (on Linux `$XDG_DATA_HOME/value-scope`): settings, the watch list, paper orders and rules, caches. `VALUE_SCOPE_DATA` overrides the folder, for tests. Secrets are only in Windows Credential Manager, never in these files.
