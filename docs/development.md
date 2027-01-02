# Development

## Commands

| Purpose | Command |
| --- | --- |
| Format | `cargo fmt` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| Test | `cargo test --workspace` |
| Lint for Windows | `scripts/windows-cargo.sh clippy --workspace --all-targets -- -D warnings` |
| Build for Windows | `scripts/build-windows.sh` (`dist/value-scope.exe`) |

Building for Windows from WSL needs the Visual Studio C++ tools and the Windows SDK on the host, and the Rust target `x86_64-pc-windows-msvc`. Linux and Windows builds have separate target folders and can run at the same time.

## Conventions

- Rust 1.89, edition 2024. Add a dependency only when it is really needed, with only the features in use. It has to build for Windows from WSL without a C compiler for Windows, so use the TLS of the system there.
- Money is a `Decimal`, never a float. Floats are only for drawing.
- Comments give the reasons that the code can't. The purpose of a file is in the `//!` at its top.
- Test names are sentences about the behavior to keep: `a_ticket_counts_once`.
- Every `unsafe` has a `// SAFETY:` comment.
- Texts on screen are in Korean and English. The Korean one is in the code: `tr!("저장")`, `trf!("{n}개")` with values, and `phrase!("저장")` for constants. The English one is in `lang/en.toml` under the Korean one, in the order of the keys. Where the same Korean is something else in English, name a table: `tr!("매수" as inline)`. `names!(sectors)` is a whole table, for names that come from outside in Korean. A text that is missing doesn't compile, and a test of `vs-lang` finds those that nothing uses. The language is chosen before anything starts, and a test has one of its own with `speak_here`. Korean is in polite style (존댓말), English in sentence case, both short and plain. An error says what is wrong and what the user can do.
- Anything from outside (server, feeds, saved files) can be missing, late or malformed. It must not cause a panic.

## Releases

Every copy of the app offers the newest release to its user, and finds it by these names:

1. Raise `version` in `Cargo.toml`, build once so that `Cargo.lock` follows, commit and push. The version has to be the one of the tag, or the app would offer the same update again and again.
2. `scripts/build-windows.sh`
3. `gh release create v1.2.3 dist/value-scope.exe`. The tag is `v` and three numbers, and the file keeps its name. Drafts and prereleases are offered to nobody.

To try the exchange itself on Windows, run a copy of the tests of `vs-data` there with `VS_UPDATE=1` and `update::tests::a_running_program_is_replaced --ignored`. It loads the real release over that copy.

## Commits

English Conventional Commits titles without a body or trailers, such as `feat(toss): cancel open orders on stop`. The scope is `core`, `toss`, `data` or `gui`, and is left out if several are involved. No AI agent is credited anywhere.

The remote is `git@github.com:err0rless/value-scope.git`, a public repository.
