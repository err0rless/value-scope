# Screen design

## The idea

**Porcelain in soft light.** The ground is a warm gray between dark and light: brighter than a dark theme, well below white, so nothing glares at night. Everything on it is ink, thinned where it matters less.

**One number, three columns, no boxes.** Every page has one big number or sentence at the same place, the upper left, which says what the page is about. The rest stands right on the ground in three equal columns. Edges that line up, size and space tell what belongs together. There are no cards, and no lines around or between things. Before a page gets a box, a line or a color, give it a better order or more space.

**Glass is what floats or is pressed:** the bar with the pages, the corners next to it, the order panel, sheets, menus, messages, the buttons of the assistant, and a knob under the finger. It bends what is behind it, has a rim of light and a soft shadow. What is only read stands on the ground.

**Little is hollowed out.** Only what is written into or pressed is a shade darker than what it lies on: fields, buttons, and the choice between buying and selling.

## Colors

Red and blue tell where a price goes, buying and selling, as everywhere in Korea. There are no others. Everything else differs by words, by shape, or by how much ink it has:

| What | How it is seen |
| --- | --- |
| Paper trading | A hatched disc and `모의투자` |
| Real money | A full disc, `실거래`, and solid ink with light text: the corner that shows the mode, and the first line of everything that orders |
| The main action of a place | A button of solid ink, one at most. One that orders is red or blue |
| What is chosen | Darker and bolder among words, a short bar at the left of a row, a shade below a tab |
| A critical filing | `중요` in front of its kind, and a larger dot on the chart |
| A loss of a company | `적자`, and a hollow bar |
| The results of a company | They are no price, so their changes only have an arrow |
| How important news are | The number of full bars, and the reasons in words |
| Averages in the chart | The longer the time, the paler and thicker the line |
| A connection | A full dot, or a ring without it |
| Something that failed | An icon, and a sentence that says what to do |
| A point of the assistant without a source | A ring and `근거 없음` |
| Made-up data | `예시` next to the title |
| Something unknown | `–`, with the reason on hover. Screen readers say `알 수 없음` |

No color is the only sign of anything: a change has an arrow or a sign, and buying, selling and real money are words. In live mode there is no frame around the window and no color of its own. `colors_only_say_what_they_mean` and `nothing_is_white` watch over this.

## Contrast

| Text | Least contrast | Where it may be used |
| --- | --- | --- |
| `TEXT` | 7:1, and 4.5:1 on a control | Everywhere |
| `MUTED`, `UP`, `DOWN` | 4.5:1 | Everywhere |
| `ON_INK` | 4.5:1 | On solid ink, red and blue |
| `FAINT`, `DATA`, `UP_MARK`, `DOWN_MARK` | – | Marks, bars and lines. Never for something that has to be read |

Rows get lighter under the pointer, as small text would lose contrast on something darker. Glass limits how dark what shines through can get. Tests watch over this, too: `every_text_can_be_read` visits every page, sheet and state of the tour (`src/app/tests/tour.rs`), draws it and measures each text against the pixels below it. Those in `glass.rs` next to it put the darkest contents behind every kind of glass, and check that none is nearly white.

## Layout

`Grid` in `ui/page.rs` has the columns, the margins and the size of the big number for every window. The pages are drawn for 1360 × 860 points, and the smallest window is 1080 × 680. In a very wide one the columns stop growing and stay in the middle, and a higher one gives more room to the curves.

| Page | Big number | Below and beside it |
| --- | --- | --- |
| 홈 | What everything is worth, in won or dollars | How that came about, my stocks, the cash, what it all consists of, my watch list. Nothing else |
| 종목 | The price | Chart, key figures, filings, results, flows and news. The order panel is the third column |
| 매매 | The cash for orders | Open orders, rules, past orders, stocks to order. The order panel is the third column |
| 시장 | The chosen indicator with its history, or a yield curve | Notable stocks, and all indicators in six groups |
| 뉴스 | The most important article | The others, by importance or by time |
| 설정 | How the account is connected | Keys, the assistant, limits, paper trading |

- The pages are in a floating bar at the bottom center. The corner on the left shows whose money orders use and how the connection is. It has `모두 중지` in live mode, and in paper mode as long as orders or rules with real money are open or on their way. The corner on the right opens the search, with the question to the assistant next to it.
- Pages end with room for the bar. What goes on above or below the place that can be seen fades out there.
- An overview shows what matters, and `모두 보기` the rest at the same place: all figures with their formulas and notes, all filings by kind.
- American stocks come first wherever both markets appear: lists, groups, the first stock that opens. Their prices are in dollars with cents, sums are in won or dollars as the user chooses. The session of the market is shown in Korean time.
- What exists only for one market leaves no hole on the page of the other.
- The curve on the first page is made of the shares that are held now, and says so. It isn't there if the past of any of them isn't known.
- An indicator that isn't live names its day or month and who publishes it. A fund that stands in for an index says so. What is a percentage itself changes in `%p`.
- Nothing waits for something that isn't on its way. Without a connection a place says so instead of pulsing.
- Long lists lay out only the rows near the window.
- The wheel turns the page from everywhere in the window, also from its edges, the bars and the order panel. Scroll bars are only there while something moves and under the pointer.

Numbers have digits of the same width and Korean units (`3,251억`, `$3.45조`). A loss is not an unknown number.

Messages drop out of the upper edge and leave by themselves. Problems and long ones stay longer, and their time only runs while the window is in use. One about an answer leaves as soon as the answer is read.

## Glass

`ui/glass.rs` draws it with a shader: a blurred picture of the page, refraction and a little dispersion at the edges, a limit for the darkness, a rim of light and a shadow. `capture` takes the picture of what has been painted so far, `panel` draws on it.

| Look | For |
| --- | --- |
| `BAR` | The bar with the pages, the corners, the buttons of the assistant |
| `INK` | The corner with the mode while orders use real money |
| `PANEL` | The order panel, which has more text and covers more |
| `SHEET`, `MENU` | Sheets, messages, menus and explanations |
| Lens, ruler | The chosen tab on its way, knobs. The ruler on a chart only bends at its edges, as prices have to stay at their height |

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
- `AI 정리` is next to the name of a stock, `요약` at every filing, `내 종목 브리핑` above the news. The answer takes the place of what is below, and closing it brings that back. A question from anywhere is a sheet with the stock on screen as its subject.
- While it works, lines of text pulse where the answer will be, with the time and a button to cancel. The rest of the app stays usable. An answer that is ready elsewhere is a message that leads there, and a dot at the button.
- Every answer names the tool, and says that it may be wrong and is no investment advice. The numbers behind a point are its sources.
- Answers are plain text. Only the addresses of the sources open, in the browser.
- A sentence only fills in the rule form. The user checks it and creates the rule as always. What a live rule is confirmed with no longer changes: going on from the form ends the question, and an answer that comes later is ignored.

## Keyboard

| Keys | What they do |
| --- | --- |
| `Ctrl+1` to `Ctrl+6`, `Ctrl+Tab` | Another page |
| `Ctrl+F`, `Ctrl+K` | Find a stock. Where orders are made, only the stock changes |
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

`VS_SIZE` (`1360x860`), `VS_SCALE` (`1.5`) and `VS_WORLD` (`sample`, `empty`, `extreme`, `live`, `broken`) choose the window and the data. The commands are in `src/app/tests/script.rs`, and those that draw in `pictures.rs` next to it. Add a new state to the tour in `tour.rs`: then its contrast is measured, and it is checked that it comes to rest. `time_for_a_frame` measures the processor time of every page at rest and while it scrolls; run it with `--release`.
