# Screen design

## The idea

**Sea glass on graphite.** The canvas is a gray without a tint, lighter than most dark themes. What is read lies in trays that are pressed into it, what is used floats above it as glass. Depth is drawn with light: a tray has shade at its upper edge and a lit lip below, glass bends what is behind it and has a rim. The lens is the mark of the app: in the logo, as the drop that flows between tabs, and as the ruler on the chart. The assistant has a sparkle instead, as people know it from elsewhere.

**Raised is lighter, recessed is darker.** Only what can be clicked is lighter than what it lies on. Information is deeper than its surroundings, and so are a chosen row and a button that can't be used yet, whose text says what is missing. Rows of text sink under the pointer, as small text would lose contrast on something lighter.

**No outlines.** Depth tells surfaces apart. Only three things have a line around them: glass at its rim, what has the keyboard focus, and bars that are hollow because something is missing or lost.

## Colors

**Everything is neutral unless a color tells something.** There are four of them, and each has one meaning:

| Color | Tells | Where |
| --- | --- | --- |
| Red and blue (`UP`, `DOWN`) | Where a price goes, buying and selling, as everywhere in Korea | Text, candles, faint bars in the order book, the chosen side and the button that orders |
| Sea glass (`ACCENT`) | The open page, and the main action of a place | A tab, one button at most |
| Amber (`LIVE`) | Real money | The sign and the word `실거래` in the corner, the first line of the order panel and of the rule form, the slider that moves the money |
| Pale yellow (`CAUTION`) | Something has failed or can't be done | An icon or a word, never a surface. If all is well, nothing is yellow |

The results of a company are no price, so their changes only have an arrow. And no color is the only sign of anything: a change has an arrow or a sign, and buying, selling and real money are words. Everything else that differs does so by words, shape or brightness, without a color:

| What | How it is seen |
| --- | --- |
| Paper trading | A hatched disc and `모의투자`. Real money has a full one |
| A critical filing | A bright disc among dark ones, and `중요` |
| A loss | `적자`, and a hollow bar |
| What is chosen | Pressed in, with a check or a bright bar at its left |
| How important news are | The number of lit bars, and the reasons in words |
| Averages in the chart | Muted tones. The longer the time, the thicker the line |
| A connection | A full dot, or a hollow one without it |
| The session of a market | A full dot for regular hours, a ring for the others, a faint dot if it is closed |
| A point of the assistant without a source | A hollow dot and `근거 없음` |
| Made-up data | `예시` in the heading |
| Something unknown | `–`, with the reason on hover |

Before something new gets a color, ask what it tells that words or a shape can't. `colors_only_say_what_they_mean` checks that amber is there whenever real money is used and never otherwise, and that nothing is yellow without a problem.

## Contrast

A mid-tone has a trap: on grays from 90 to 148 no color of text reaches 7:1, neither white nor black. So the brightest surface stays right below that gap, and everything that is small or colored lies in trays, which are a little deeper.

| Text | Least contrast | Where it may be used |
| --- | --- | --- |
| `TEXT` | 7:1, and 4.5:1 on a control | Everywhere |
| `MUTED` | 4.5:1 | Everywhere |
| `QUIET`, `UP`, `DOWN` | 4.5:1 | In trays, on panels and sheets. Not on the canvas, the bars at the bottom or anything raised |
| `ACCENT`, `CAUTION` | 4.5:1 | Everywhere |
| `LIVE` | 4.5:1 | On panels and sheets, and above its own shade on the bar |
| `FAINT` | – | Never for something that has to be read |

Glass limits how bright what shines through can get, so text stays readable over anything. Tests watch over this: `every_text_can_be_read` visits every page, dialog and state of the tour (`src/app/tests/tour.rs`), draws it and measures each text against the pixels below it. Those in `glass.rs` next to it put the brightest contents behind every kind of glass.

## Layout

- The pages are in a floating bar at the bottom center. The corner on the left shows whose money orders use and how the connection is. It has `모두 중지` in live mode, and in paper mode as long as orders or rules with real money are open or on their way. The corner on the right opens the search, with the question to the assistant next to it.
- Pages end with room for the bar, so nothing stays hidden behind it.
- The stock page has the price, the chart, the key figures and the filings above the fold, and the order panel always at the right. In very wide windows the panel stays next to the page, not at the far edge.
- The rule form has what to wait for on the left, and the values, the whole rule as a sentence and the button on the right.
- American stocks come first wherever both markets appear: lists, filters, the first stock that opens. Their prices are in dollars with cents, sums are in won or dollars as the user chooses. The session of the market is shown in Korean time.
- What exists only for one market leaves no hole on the page of the other.
- The smallest window is 1080 × 680 points. Long lists lay out only the rows near the window.
- The wheel turns the page from everywhere in the window, also from its edges, the bars and the order panel. What goes on above or below the place that can be seen fades out there.

Numbers have digits of the same width and Korean units (`3,251억`, `$3.45조`). A loss is not an unknown number.

Messages drop out of the upper edge and leave by themselves. Problems and long ones stay longer, and their time only runs while the window is in use. One about an answer leaves as soon as the answer is read.

## Glass

`ui/glass.rs` draws it with a shader: a blurred picture of the page, refraction and a little dispersion at the edges, a limit for the brightness, a rim of light and a shadow. `capture` takes the picture of what has been painted so far, `panel` draws on it.

| Look | For |
| --- | --- |
| `BAR` | The bars at the bottom |
| `PANEL` | The order panel, which has more text and covers more |
| `SHEET`, `MENU` | Dialogs, messages and explanations |
| Lens, ruler | The chosen tab on its way, knobs. The ruler on the chart only bends at its edges, as prices have to stay at their height |

If the shaders don't work, everything is opaque and looks the same otherwise.

## Motion

Springs, a little quicker than Apple's, in `ui/motion.rs`. A new target takes over the current speed. Only what is painted moves: a button can be clicked where it ends up from the first frame on. Everything comes to rest within three quarters of a second, and then no frame is drawn until something changes. When animations are off in Windows, nothing moves.

## Real money

See [trading-safety.md](trading-safety.md) for the rules. On screen:

- Everything that can make an order says whose money it uses. The order panel starts with a line for it, titles and buttons say `실제 매수` or `모의 매수`, and the corner always shows the mode. That can be told apart without seeing any color.
- **Real money only moves by sliding.** Sending a live order, turning live trading on, and starting a live rule need a knob to be pulled to the other end. No click, double click or Enter key does it. With the keyboard it takes five presses of the right arrow key.
- **A live rule is confirmed like an order,** also a paused one that starts again. Its page has the rule as a sentence, what its order comes to (a bracket has two), and what the broker warns of. The knob can't be pulled before all of that is there, and there is none if something speaks against the rule.
- `모두 중지` and `Ctrl+Shift+X` work whenever there is something with real money to stop, whatever the mode is, and above every sheet too.
- The second click of a double click is ignored where something new has appeared under the pointer.
- Only the ticket that was asked for last is shown, once. One that comes after the user has asked for something else or has left changes nothing on the screen.

## The assistant

See [ai.md](ai.md) for what it may do. It helps where the user already is, and is no chat:

- Until a tool is chosen, only the settings mention it.
- `AI 정리` is next to the key figures, `요약` at every filing, `내 종목 브리핑` above the news. The answer about a stock takes the place of the filings, and closing it brings them back. A question from anywhere is a sheet with the stock on screen as its subject.
- While it works, lines of text wait under a moving lens, with the time and a button to cancel. The rest of the app stays usable. An answer that is ready elsewhere is a message that leads there, and a dot at the button.
- Every answer names the tool, and says that it may be wrong and is no investment advice. The numbers behind a point are its sources.
- Answers are plain text. Only the addresses of the sources open, in the browser.
- A sentence only fills in the rule form. The user checks it and creates the rule as always. What a live rule is confirmed with no longer changes: going on from the form ends the question, and an answer that comes later is ignored.

## Keyboard

| Keys | What they do |
| --- | --- |
| `Ctrl+1` to `Ctrl+5`, `Ctrl+Tab` | Another page |
| `Ctrl+K` | Find a stock. Where orders are made, only the stock changes |
| `Ctrl+J` | Ask the assistant |
| `F5`, `Ctrl+R` | Get everything again |
| `Ctrl+Shift+X` | Stop everything, in live mode or while something with real money is open |
| Arrows, `+`, `-` | Move and zoom the chart, move a slider |

`Tab` reaches every control and scrolls to it, and passes over what only scrolls. Each control has a name for screen readers, which the tests use as well. No button that orders has the focus by default.

## Looking at it without a window

The screen can be drawn into PNG files on Linux, with the real shader and made-up data:

```sh
VS_SHOTS=$PWD/shots VS_SCRIPT='page 종목; move 400 330; rest; shot chart' \
  cargo test -p vs-gui --lib -- --ignored --exact app::tests::pictures::pictures
```

`VS_SIZE` (`1360x860`), `VS_SCALE` (`1.5`) and `VS_WORLD` (`sample`, `empty`, `extreme`, `live`, `broken`) choose the window and the data. The commands are in `src/app/tests/script.rs`, and those that draw in `pictures.rs` next to it. Add a new state to the tour in `tour.rs`: then its contrast is measured, and it is checked that it comes to rest. `time_for_a_frame` measures the processor time of every page; run it with `--release`.
