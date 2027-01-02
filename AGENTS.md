# ValueScope

A Windows desktop app for one investor: their Toss Securities account, Korean and American stocks, news, filings and company figures on one screen, with manual and automatic trading. Written in Rust with egui, developed in WSL and cross-built for Windows.

This file is the map of [docs/](docs). Read only what the task needs.

| Document | When to read it |
| --- | --- |
| [docs/architecture.md](docs/architecture.md) | New here, or changing several crates: crates, threads, commands and events |
| [docs/trading-safety.md](docs/trading-safety.md) | Any change that touches orders, rules, keys or the account |
| [docs/data-sources.md](docs/data-sources.md) | Changing quotes, news, filings or figures: where data comes from, its terms, how ratios are computed |
| [docs/ai.md](docs/ai.md) | Changing what the assistant does, sends or may do |
| [docs/design.md](docs/design.md) | Changing the screen: colors, glass, motion, layout |
| [docs/development.md](docs/development.md) | Every code change: commands, tests, conventions, commits |

## Always

- **Never send a real order, and never call an endpoint that changes the account, while developing or testing.** Tests use a local fake server. See [trading-safety.md](docs/trading-safety.md).
- **Never ask for, print, log or commit keys, tokens, account numbers or holdings.** The repository is public.
- Commits have an English Conventional Commits title only, with no body or trailers. Never credit an AI agent in commits, pull requests, code or documents.
- Before a commit, `cargo fmt`, clippy (`-D warnings`) and the tests must pass, for Windows too if `cfg(windows)` code changed.
- Code, comments and documents are in English. Texts on screen are in Korean in the code, with `tr!`, `trf!` and `phrase!` of `vs-core`, and in English in [lang/en.toml](lang/en.toml).
- A number that is unknown is shown as unknown. Never guess, and always mark samples as samples.
- When behavior changes, update the documents in the same commit.
