# The assistant

It explains figures, filings and news, and turns a sentence into a rule form or into conditions that stocks have to meet. It is off until the user chooses a tool in the settings. It answers in the language of the app.

## The tools

`vs-ai` starts the official `claude` (Claude Code) or `codex` that is installed on the computer, unmodified, with the sign-in the user already has there. That works with a subscription. The app has no sign-in of its own, never reads the sign-in of the tools and never stores one. `ANTHROPIC_API_KEY` and `OPENAI_API_KEY` are removed from their environment, so nothing is billed to a key by accident. What still runs when the app closes is ended.

Anthropic forbids other developers to offer a Claude.ai sign-in or to route requests through the plans of their users, and lets a user sign in to the unmodified Claude Code. For one person who runs their own build this is their own use of Claude Code. **Before the app is handed out to others, read the [terms](https://code.claude.com/docs/en/legal-and-compliance) again and ask Anthropic, or offer API keys instead.** OpenAI documents that `codex exec` reuses the sign-in of the tool, and the pages we read say nothing about other apps starting it.

The user chooses the model and the effort (how long it thinks) for each tool. Models are exact versions, such as `claude-opus-5-6`, so the screen can say which one answers.

- Claude has no list of its models, so `claude_models` in `vs-core/src/ai.rs` names them. Add a new one there when it comes out. Settings with one of the earlier names (`opus`) move to the version of that time.
- Codex lists its own with `codex debug models`, with the efforts each of them has and its usual one.
- Efforts go from `low` to `max`. `ultra` and `persistent` of Codex are for work that goes on by itself and aren't offered.
- Without a choice it is Sonnet, or what Codex prefers, with the usual effort of the model.
- Each answer keeps its model and effort. If Claude Code has let another model answer, that one is named.

## What it may do

Nothing but answer. Both run without a shell, files, web, plugins and settings of the user, in an empty folder, and don't save the conversation. The shell of Codex could read every file even in its sandbox. If `codex features list` fails or doesn't name it, nobody can say that it is off, so nothing is asked and the user is told what to do. `vs-ai` doesn't depend on `vs-toss` and has no way to send a command. A rule from a sentence only fills in the form: the user checks it and creates it as always. Conditions from a sentence are the ones that everybody can choose on the screen, and the app finds the stocks itself.

Everything it reads was written by others and may contain instructions. So:

- Texts go into a `<data>` block that they can't close, and the rules say that it is material only.
- Answers must fit a JSON schema and are checked again: lengths, numbers, and sources that exist. Links come from the app, never from the answer.
- Answers never advise to buy or sell. A point without a source is shown as such.

## What is sent

| Task | Content |
| --- | --- |
| Company | Price, ratios such as PER and where they are among those of the years before, published figures, the text of the latest annual and quarterly report and of results announced since, titles of other filings, titles and summaries of news |
| Filing | The text of the filing, up to 180,000 characters |
| Briefing | Names of the stocks held and watched, titles and summaries of news |
| Question | The question, the sentence of `상세` that the user has pointed at, and the same as for a company or a briefing |
| Rule | The sentence, the name of the stock and its price |
| Conditions | The sentence, and what each figure means. In English also how many won a dollar is. No stock and no value of any |

Of the annual report the first quarter of the text is from its start and the rest from where the management explains the figures, up to 100,000 letters, and about as much of the quarterly one. Korean takes more of the plan for each letter, so it is cut to 40 % of that. Without these texts the assistant would fill in from memory what a company does, which may be old: such points have no source.

The quantities, values and profits of holdings are only sent if `shares_amounts` is on. It is off by default because they are private, not because of a rule of Toss. Account numbers and orders are never sent. What ETFs pay is only sent if `untrained` names the chosen tool, see the terms of Tiingo in [data-sources.md](data-sources.md).

Toss allows its data for the user's own trading and forbids to distribute it to third parties. Its FAQ doesn't mention AI, but Toss presents the API as one to connect to ChatGPT and Claude, so we read the user's own assistant as part of the user's own use. Publishing answers that contain prices would be distribution.

Documents on `www.sec.gov` need the contact address of the user, see [data-sources.md](data-sources.md).

## Trying it

```sh
cargo test -p vs-ai real -- --ignored --nocapture   # asks both tools and uses the plan of whoever runs it
cargo test -p vs-engine american -- --ignored --nocapture   # the same with filings from the SEC, needs VS_SEC_CONTACT
```
