# Screen design

## The idea

**Sea glass on slate.** The canvas is slate in a tone between dark and light. What is read lies in trays that are pressed into it, what is used floats above it as glass. Depth is drawn with light: a tray has shade at its upper edge and a lit lip below, glass bends what is behind it and has a rim. The lens is the mark of the app: in the logo, as the drop that flows between tabs, and as the ruler on the chart.

**Raised is lighter, recessed is darker.** Only what can be pressed is lighter than what it lies on. Rows of text sink under the pointer instead, as small text would lose contrast on something lighter.

## Contrast

A mid-tone has a trap: on grays from 90 to 148 no color of text reaches 7:1, neither white nor black. So the brightest surface stays right below that gap, and everything that is small or colored lies in trays, which are a little deeper.

| Text | Least contrast | Where it may be used |
| --- | --- | --- |
| `TEXT` | 7:1 | Everywhere |
| `MUTED` | 4.5:1 | Everywhere |
| `QUIET`, `UP`, `DOWN` | 4.5:1 | In trays, on panels and sheets. Not on the canvas or the bars at the bottom |
| `ACCENT`, `CAUTION`, `LIVE` | 4.5:1 | Everywhere |
| `FAINT` | – | Never for something that has to be read |

Glass limits how bright what shines through can get, so text stays readable over anything.

## Colors

| Color | Meaning |
| --- | --- |
| Red and blue | Up and down as in Korea, buying and selling. Never alone: there is always an arrow, a sign or a word |
| Sea glass (`ACCENT`) | What is chosen, and the one thing to do in a place |
| Amber (`LIVE`) | Real money. Nothing else is amber |
| Pale yellow (`CAUTION`) | What to look at first: critical filings, losses, problems |
| Hatching | Paper trading, as it isn't real |

Made-up data has the tag `예시` in the heading of its tray.

## Layout

- The pages are in a floating bar at the bottom center. The corner on the left shows where orders go and how the connection is, and has `모두 중지` while real money is used. The corner on the right opens the search (`Ctrl+K`).
- Pages end with room for the bar, so nothing stays hidden behind it.
- The stock page has the chart, the key figures and the filings above the fold, and the order panel always at the right.
- American stocks come first wherever both markets appear: lists, filters, the first stock that opens. Their prices are in dollars with cents, sums are in won or dollars as the user chooses. The session of the market is shown in Korean time.
- What exists only for one market leaves no hole on the page of the other.
- The smallest window is 1080 × 680 points. Long lists lay out only the rows near the window.

Numbers have digits of the same width and Korean units (`3,251억`, `$3.45조`). Something unknown is `–` with the reason on hover. A loss is a word (`적자`), not an unknown number.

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

Springs, a little quicker than Apple's, in `ui/motion.rs`. A new target takes over the current speed. Only what is painted moves: a button can be clicked where it ends up from the first frame on. Everything comes to rest, and then no frame is drawn until something changes. When animations are off in Windows, nothing moves.

## Real money

See [trading-safety.md](trading-safety.md) for the rules. On screen:

- The corner, the edge of the window, the order panel and the ticket turn amber. Everything that can make an order says which kind of money it uses.
- **Real money only moves by sliding.** Sending a live order, turning live trading on, and starting a live rule need a knob to be pulled to the other end. No click, double click or Enter key does it. With the keyboard it takes five presses of the right arrow key.
- `모두 중지` and `Ctrl+Shift+X` work at any time, above every sheet too.
- The second click of a double click is ignored where something new has appeared under the pointer.

## Looking at it without a window

The screen can be drawn into PNG files on Linux, with the real shader and made-up data:

```sh
VS_SHOTS=$PWD/shots VS_SCRIPT='page 종목; move 400 330; rest; shot chart' \
  cargo test -p vs-gui --lib -- --ignored --exact app::tests::pictures::pictures
```

`VS_SIZE` (`1360x860`), `VS_SCALE` (`1.5`) and `VS_WORLD` (`sample`, `empty`, `extreme`, `live`, `broken`) choose the window and the data. The commands are in `src/app/tests/pictures.rs`. `time_for_a_frame` measures the processor time of every page; run it with `--release`.
