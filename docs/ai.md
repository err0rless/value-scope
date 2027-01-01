# The assistant

It explains figures, filings and news, and turns a sentence into a rule form. It is off until the user chooses a tool in the settings.

## The tools

`vs-ai` starts the official `claude` (Claude Code) or `codex` that is installed on the computer, unmodified, with the sign-in the user already has there. That works with a subscription. The app has no sign-in of its own, never reads the sign-in of the tools and never stores one. `ANTHROPIC_API_KEY` and `OPENAI_API_KEY` are removed from their environment, so nothing is billed to a key by accident.

Anthropic forbids other developers to offer a Claude.ai sign-in or to route requests through the plans of their users, and lets a user sign in to the unmodified Claude Code. For one person who runs their own build this is their own use of Claude Code. **Before the app is handed out to others, read the [terms](https://code.claude.com/docs/en/legal-and-compliance) again and ask Anthropic, or offer API keys instead.** OpenAI documents that `codex exec` reuses the sign-in of the tool, and the pages we read say nothing about other apps starting it.

## What it may do

Nothing but answer. Both run without a shell, files, web, plugins and settings of the user, in an empty folder, and don't save the conversation. `vs-ai` doesn't depend on `vs-toss` and has no way to send a command. A rule from a sentence only fills in the form: the user checks it and creates it as always.

Everything it reads was written by others and may contain instructions. So:

- Texts go into a `<data>` block that they can't close, and the rules say that it is material only.
- Answers must fit a JSON schema and are checked again: lengths, numbers, and sources that exist. Links come from the app, never from the answer.
- Answers never advise to buy or sell. A point without a source is shown as such.

## What is sent

| Task | Content |
| --- | --- |
| Company | Price, ratios such as PER, published figures, titles of filings and news |
| Filing | The text of the filing, up to 180,000 characters |
| Briefing | Names of the stocks held and watched, titles of news |
| Question | The question, and the same as for a company or a briefing |
| Rule | The sentence, the name of the stock and its price |

The quantities, values and profits of holdings are only sent if `shares_amounts` is on. It is off by default because they are private, not because of a rule of Toss. Account numbers and orders are never sent.

Toss allows its data for the user's own trading and forbids to distribute it to third parties. Its FAQ doesn't mention AI, but Toss presents the API as one to connect to ChatGPT and Claude, so we read the user's own assistant as part of the user's own use. Publishing answers that contain prices would be distribution.

Documents on `www.sec.gov` need the contact address of the user, see [data-sources.md](data-sources.md).

## Trying it

```sh
cargo test -p vs-ai real -- --ignored --nocapture   # asks both tools and uses the plan of whoever runs it
cargo test -p vs-engine american -- --ignored --nocapture   # the same with filings from the SEC, needs VS_SEC_CONTACT
```
