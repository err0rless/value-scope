# Screen design

## The idea

**Porcelain and ink.** By day the ground is porcelain in soft light: a warm gray, well below white, so nothing glares. Everything on it is ink, thinned where it matters less. At night both change places: the ground is dry ink, a warm gray well above black, and everything on it is porcelain.

**One number, three columns, no boxes.** Every page has one big number or sentence at the same place, the upper left, which says what the page is about. The rest stands right on the ground in three equal columns. Edges that line up, size and space tell what belongs together. There are no cards, and no lines around or between things. Before a page gets a box, a line or a color, give it a better order or more space.

**Glass is what floats or is pressed:** the bar with the pages, the corners next to it, the order panel, sheets, menus, messages, the buttons of the assistant, a knob under the finger, and what is being moved to another place. It bends what is behind it, has a rim of light and a soft shadow. What is only read stands on the ground.

**Little is hollowed out.** Only what is written into, pressed or chosen differs by a shade from what it lies on: fields, buttons, the chosen one of several words, and the choices between buying and selling and between light and dark.

## Colors

Red and blue tell where a price goes, buying and selling, as everywhere in Korea. The only other color is the green dot of a connection that works. Everything else differs by words, by shape, or by how much ink it has:

| What | How it is seen |
| --- | --- |
| Paper trading | A hatched disc and `모의투자` |
| Real money | A full disc, `실거래`, and the strongest surface there is, solid ink with light text or solid porcelain with dark text: the corner that shows the mode, and the first line of everything that orders |
| The main action of a place | A button of the same solid surface, one at most. One that orders is red or blue |
| What is chosen | Among words stronger, bolder and on a soft ground, a short bar at the left of a row, a shade below a tab. The parts of a page are such words as well, only larger |
| A critical filing | `중요` in front of its kind, and a larger dot on the chart |
| A loss of a company | `적자`, and a hollow bar |
| The results of a company | They are no price, so their changes only have an arrow |
| How important news are | The number of full bars, and the reasons in words. Next to the name of a theme or a field there is one bar: the more articles the longer, and the more important the first of them the darker |
| Averages in the chart | The longer the time, the paler and thicker the line |
| A connection | A full green dot, or a ring without it, and a word next to it |
| Something that failed | An icon, and a sentence that says what to do |
| A point of the assistant without a source | `AI 배경지식` in small letters where the numbers of the sources would be. It may be right, but is not from what the app has sent, and may be old |
| Made-up data | `예시` next to the title, or once at the top if all of a page is made up |
| Something unknown | `–`, with the reason on hover. Screen readers say `알 수 없음` |
| An own amount while it is hidden | Digits that are out of focus. They are made up and always the same. Screen readers say `숨김` |

No color is the only sign of anything: a change has an arrow or a sign, and buying, selling and real money are words. In live mode there is no frame around the window and no color of its own. `colors_only_say_what_they_mean` and `nothing_is_white_or_black` watch over this.

## Light and dark

The user chooses `라이트`, `다크` or `시스템 설정` in the settings, which follows Windows, also while the app is running. At first it is light. Sizes, places, glass and motion are the same in both, only the colors differ:

| | Light | Dark |
| --- | --- | --- |
| The ground | Porcelain | Dry ink |
| Text, lines, curves | Ink | Porcelain |
| Real money, the main button | Solid ink | Solid porcelain |
| Fields | A shade darker | A shade darker |
| Buttons | A shade darker | A shade lighter |
| Red and blue | Deep | Lighter, of the same hue |
| What shines through glass | Never too dark for the text | Never too bright for the text |

`theme/palette.rs` has all colors: one `Palette` for each mode, and a function for each color that gives the one in use. A new color gets a value in both. No page asks which mode it is. The change is a short way from one palette to the other, and a jump when animations are off in Windows. The title bar goes along. The choice is read before the first frame, so a start never shows the wrong one.

## Contrast

| Text | Least contrast | Where it may be used |
| --- | --- | --- |
| `text` | 7:1, and 4.5:1 on a control | Everywhere |
| `muted`, `up`, `down` | 4.5:1 | Everywhere |
| `on_solid` | 4.5:1 | On the solid surface |
| `on_color` | 4.5:1 | On red and blue |
| `faint`, `data`, `up_mark`, `down_mark`, `works` | – | Marks, bars and lines. Never for something that has to be read |

Rows get lighter under the pointer, as small text would lose contrast on something darker. At night they do so by less. Glass limits what shines through, by day how dark it can get and at night how bright. Tests watch over this, too, in both modes: `every_text_can_be_read_by_day` and `every_text_can_be_read_at_night` visit every page, sheet and state of the tour (`src/app/tests/tour.rs`), draw it and measure each text against the pixels below it. Those in `glass.rs` next to it put the darkest and the brightest contents behind every kind of glass, and check that none is nearly white or black.

## Layout

`Grid` in `ui/page.rs` has the columns, the margins and the size of the big number for every window. The pages are drawn for 1360 × 860 points, and the smallest window is 1080 × 680. In a very wide one the columns stop growing and stay in the middle, and a higher one gives more room to the curves.

| Page | Big number | Below and beside it |
| --- | --- | --- |
| 홈 | Which way S&P 500 and 코스피 went, as a sentence | Six indicators, the most important news, my watch list. Nothing about what I own |
| 계좌 | What everything is worth, in won or dollars | How that came about, the cash, what it all consists of, my stocks. Nothing else, but a word beside the cash leads on to `배당` |
| 배당, below 계좌 | What has come in during the last year, in won or dollars | Each month or each year, what a year would bring from now on, the last payments, and every stock with what it pays |
| 종목 | The price | Chart, what I have of it, filings, news, results and flows. The company in numbers is the third column |
| 상세, below 종목 | How the business goes and what the market pays for it, in two sentences | Five subjects, each with an answer, a sentence and its figures, and the charts of the chosen one in the third column. Then what its owners get, the company among others of the same business, and of a Korean stock what is borrowed |
| 매매 ([off for now](trading-safety.md#trading-is-off-for-now)) | The cash for orders | Open orders, rules, past orders, stocks to order. The order panel is the third column |
| 시장, `지표` | The chosen indicator with its history, or a yield curve | Notable stocks, and all indicators in six groups |
| 시장, `종목 찾기` | How many stocks meet the conditions | All of them in a table, and what is ready-made beside the number. The conditions are the third column |
| 뉴스 | The most important article | The others by theme, by field or by stock, and how many there are of each |
| 설정 | How the account is connected | The logo with the name and the version above it, and whether there is a newer one. Light or dark, the assistant, keys, limits, paper trading. What is kept where is told on a sheet behind `저장과 전송 안내` |

- The pages are in a floating bar at the bottom center. In a small window its tabs are a little narrower, as the corners need the room. The corner on the left shows whose money orders use and how the connection is. It has `모두 중지` in live mode, and in paper mode as long as orders or rules with real money are open or on their way in any account. The corner on the right opens the search, with the question to the assistant next to it.
- Pages end with room for the bar. What goes on above or below the place that can be seen fades out there.
- An overview shows what matters, and `모두 보기` the rest at the same place, such as all filings by kind or all news about a theme.
- Nothing is ordered on the page of a stock. `매매` next to its name goes on to the page for orders, with the same stock. `상세` beside it leads [one level deeper](#one-level-deeper).
- The company in numbers is always there, without a click. At the top are PER, PBR, EV/EBITDA and the dividend yield with their place among those of earlier days, and the curve of the chosen one. How far that goes back is next to the heading. Where there is too little of it, only the figures are there. Then come what the company earns, how it grows, what it owes, what its owners get, and its size. Small columns in front of a share are the years before.
- A fund has no such numbers. What it pays takes their place: its yield among those of earlier days, what each year has brought, how often that was more than the year before, and the last payments. All of it follows from what is in the fund, so nothing there praises or blames it. A rate that begins with nearly nothing says nothing, and is left out.
- Every figure explains itself under the pointer and with the focus: what it is, its formula with the numbers of this company, how to read it, or why it is missing. How it compares with others is told one level deeper, and nothing anywhere advises anybody.
- The chart names the highest and the lowest price of what can be seen, with the day, right at the candle. They go along when it is moved or zoomed.
- The chart offers a year as soon as there is one, and then as many whole years as there are, five at most. Where candles would be thinner than two points, a line through the last prices takes their place.
- American stocks come first wherever both markets appear: lists, groups, the first stock that opens. Only in `내 종목` and `관심 종목` can the user turn that around. American prices are in dollars with cents, sums are in won or dollars as the user chooses. The session of the market is shown in Korean time.
- What exists only for one market leaves no hole on the page of the other.
- On `시장` a span is offered only if the history reaches back that far, up to five years. What was chosen stays the choice: an indicator with less shows the next shorter span.
- `시장` has two parts, the large words at its top: `지표` and `종목 찾기`. Its tab shows the one that was there last, as it was left.
- `종목 찾기` is for somebody who knows none of the figures and for somebody who knows all of them. A ready-made choice, a few words for the assistant and a click on a figure all lead to the same conditions in the same column, where each can be changed, so nobody has to choose a way first. What they find is never called good: the number says how many there are, the line below it of which month most figures are, and the last line of the conditions that this is no advice.
- Above the slider of a condition stands how many stocks there are at each place, of those that meet all others. So one sees what a limit takes away before moving it. Its stops are values that people use, and its ends are no limit. A click on the limits turns the slider into two fields for exact numbers, at the same place.
- If no stock meets all conditions, the page names the one without which most would, and takes it away with a click. What only American companies tell says so at the condition.
- The number and the conditions stay in view, and only the table scrolls below its heads. It has the figures of the conditions first and then the usual ones, as many as there is room for, and always the one that decides the order. The others are told at the row. What isn't known comes last in both directions.
- A country of which no figures are there has `–` stocks and not 0, and a word about why.
- `뉴스` has three parts, the large words at its top: `시장 전체`, `분야별` and `종목별`. In each of them what belongs together stands together, at most three articles of a theme, a field or a stock. The group with the most important article comes first, or the one with the newest. No headline is there twice.
- The list beside the large article has every group, also those without a place of their own because another one has their only article, and one line names what nobody writes about. Of stocks it has nine at most, and a menu for the others.
- An article is about the market, a field or a company, but may name stocks in any case. `종목별` has all that name one, so nothing about a stock of the user is missed there. First come those that they have, then those that they watch, then others. The name of each leads to its page, and `모두 보기` above the news there leads back to all about it.
- The tab of `뉴스` shows what was there last. `모두 보기` on `홈` leads to something of each theme, field or stock in any case.
- Nothing on `뉴스` is a judgement. It says how important an article is by the rules of the app, why, how many publishers have it, and how old it is.
- A group whose last article goes while the user looks at it stays, and says so. While the source can't be reached, the articles from before stay as well, with a word about that.
- `홈` can be seen by anybody. It tells nothing about the money of the user, not even which news are about stocks that they own, and it looks the same whatever that is. `nothing_tells_what_the_user_owns` watches over this.
- The sentence at the top of `홈` follows from two numbers that stand below it. It says who rose and who fell, but neither how much that means nor why. It is about one day, which stands above it, and only a value of another day says its own there. What trades in America is of the present day until its session ends, also after midnight in Korea.
- The curve on `계좌` is made of the shares that are held now, and says so. It isn't there if the past of any of them isn't known, and goes back as far as all of them are traded, up to five years. A row of `내 종목` has no explanation, as everything about the holding is in the row.
- An indicator that isn't live names its day or month and who publishes it. A fund that stands in for an index says so. What is a percentage itself changes in `%p`.
- Nothing waits for something that isn't on its way. Without a connection a place says so instead of pulsing. What is on its way to `홈` has its place there from the first frame on, so nothing moves when it comes.
- Long lists lay out only the rows near the window.
- The wheel turns the page from everywhere in the window, also from its edges, the bars and the order panel. Scroll bars are only there while something moves and under the pointer.

Numbers have digits of the same width and the units of the language: `3,251억`, `$3.45조`, or `₩325B`, `$3.45T`. English words are wider, so what has a fixed width is measured in both languages. A loss is not an unknown number.

Messages drop out of the upper edge and leave by themselves. Problems and long ones stay longer, and their time only runs while the window is in use. One about an answer leaves as soon as the answer is read.

### One level deeper

`상세` is for who wants to know more about a company without being an expert (`app/detail.rs`). The page of the stock stays as light as it is, and what this one adds are sentences. A figure is there to prove one.

- **Five subjects, five sentences:** `가격`, `성장`, `수익성`, `재무 안전` and `주주환원`. Each has an answer of a word or two, the same as a sentence, and the two or three figures that it is made from. A click shows its charts. Fixed rules in `detail/findings.rs` make all of it, without the assistant, and the two sentences at the top come from the same rules.
- **A sentence claims no more than its figures show.** What nobody can tell has `–` instead of an answer, and the reason as its sentence. The answers are plain words without a color or an arrow, and never say what to do.
- Here a company is only compared with its own past: the price with what it was on the days before, a margin with the middle of the business years before, sales and earnings with the year before, where less than 2 % is no change. When the last quarter went the other way than the year, the sentence says both.
- A loss has no PER, so the price is measured against the equity, and against the sales if that is gone. A bank tells no sales, so it is described by what it earns and owes for its equity. Who pays its owners in spite of a loss is said to do that.
- `같은 업종과 비교` puts the company among those of its narrowest line of business in which at least six tell their figures. A menu has the wider ones. Two kinds of shares of a company count once. The line of a figure goes from the lowest to the highest of them, with the median in the middle and the stock at its rank: by value, a single company far out would push all others together. Above the lines stands which end people usually look for. What a market doesn't tell has no row.
- Everything in that part comes from the [figures of all companies](data-sources.md#figures-of-all-companies), which are of the last twelve months, as its heading says. They are never set against the figures above, which are of business years.
- Beside it stand the next larger and smaller companies with the chosen figure, and lead to their own pages.
- Of a Korean stock there are short sales, purchases on credit and lent shares: what each of them is, how much there is, and whether that is a lot for this stock.
- [`배당`](#dividends) comes right after the five subjects.
- **Everything else is at the end,** for who wants to see it all (`detail/everything.rs`): how highly the company is valued, how its price has moved, and each line of the reports by year or by quarter, with what follows from them. Nothing above refers to it. A line that no period knows is left out, and the periods stand above each group again. The newest one is bolder. What a name means shows when the pointer is on the name, never over the numbers.
- A fund has no such button, as its own page shows all that is known. Who gets there by way of the history reads why there is nothing.
- It is a place of its own for the way back and forward. `Esc`, the button in the upper left and the tab of `종목`, which stays lit, lead up. For who came from there that is the way back, so no place is there twice.

### The way to a figure

`G` on `상세`, or `지표 찾기` at the end of its first line, opens a search for everything that stands there (`app/detail/find.rs`). It looks and works like the search for stocks, with which it shares the sheet (`ui/lookup.rs`).

- **What can be found comes from the lists that the page is drawn from,** so a new line is there by itself. Only what people call it besides that has a list of its own (`find/names.rs`): `P/E`, `시총`, `빚`. Tests look for everything that stands on the page, let the page go to all of it, and see to it that every other name still belongs to a line.
- Before somebody types there are the nine figures that most people look for. Each hit says what it is now and where it stands, so nobody has to go there for the number alone.
- What is called just that comes first, then what begins with it, then what has it somewhere, and the own name counts more than another one. Where several lines begin (`모아 보기`) comes before each of them. A figure that stands in several places leads to the list of all figures, and the others follow.
- Only letters and digits count, and Hangul goes by the keys that write it (`find/letters.rs`). So a syllable that is half there fits, and so do the first consonants (`ㅂㄷ`) and what was typed with the other keyboard (`ㅔㄷㄱ`). A word may also be about the place: `비교 roe`.
- The page shows first what the line belongs to, as if somebody had clicked it: years or quarters, a subject, the others with that figure. Then the line comes to the middle, and the beginning of several to the top. A line of the reports keeps its years in sight. What can be seen well already stays where it is.
- The light of a row and the bar of something chosen mark it for two seconds (`ui/spot.rs`), without another color.
- What nobody tells is found as well and says why: `공시에 없음`, `계산할 수 없음`, `배당 없음`, `국내 종목만`. It can't be chosen, as there is nothing to go to.
- The key only means that while nobody types and nothing is open above the page. On a Hangul keyboard it writes `ㅎ`, so its place counts, and neither letter gets into the field, however long it is held.

### Dividends

What a stock pays stands on `상세` (`app/detail/dividends.rs`), and what has come of all stocks one level below `계좌` (`app/income.rs`).

- **One sentence says how reliable it is and what it is paid from:** `12년 연속 늘렸고 순이익의 68%를 줍니다.` Fixed rules in `detail/dividends/words.rs` make it. A run that goes back as far as anybody knows is `20년 이상`. Who pays no more is told first, with the month of the last payment, and that is no fall of 100 %. Who has never paid has one line and no empty chart.
- **Only what comes every year is compared.** What came once and far above everything around it stands on the other part of its bar in a lighter tone, is cut off where it would make the others small, and counts neither for a rate nor for a run. A year that has hardly begun is no fall.
- What is paid in dollars by a company that reports in another currency moves with the exchange rate as well. So it has become more or less, and nobody has raised or cut it.
- **Nobody promises a payment.** What a Korean company has decided is told with both of its days. Of an American one there only is the day of the year before, which is called that.
- The years of a Korean company come from its reports, which go back farther than its announcements. So do those of an American one as long as there is no key of Tiingo, and where the payments would be stands why there are none.
- What the last twelve months have brought for the price of now is `주가 대비`. `배당수익률` is worked out from the reports and may differ a little, and two values with the same name on a page would look like a mistake.
- `모두 보기` puts every payment in the place of what is below the bars, a year in each line.
- On `배당` the large number is what has arrived, in won of the day on which it came. Taxes are told where the broker tells them, and never worked out.
- **What is expected is the past once more,** and the heading says so: the shares of now times what each of them got in the last twelve months. A stock of which nobody knows that is counted (`6개 중 3개 종목`) and named below the table with the reason, and is never taken for one that pays nothing.
- The stocks stand in the order of what is expected of them. While the first answers come they stay in that of their values, or the rows would jump with each of them. What was sold comes last, with what it has brought.
- **Nothing of it is kept.** The terms of Tiingo only allow it to be there for who looks at it. However somebody leaves the two places, `app/looking.rs` tells the engine at the end of the same frame, and what was made from it goes as well.
- Like `상세`, `배당` is a place of its own for the way back and forward, and `Esc`, the button in the upper left and the tab of `계좌` lead up.

## The name

`wordmark.rs` paints the name from `assets/wordmark.svg`: small letters in two lines of five, as high together as the V of the logo beside them. It is only for that place at the top of the settings and for the README. Everywhere else the name is plain text, `ValueScope`. The letters are outlines of our own, without a font, and the version beside them is as high as they are.

## Glass

`ui/glass.rs` draws it with a shader: a blurred picture of the page, refraction and a little dispersion at the edges, a limit for what shines through, a rim of light and a shadow. The material of each look is in the palette. `capture` takes the picture of what has been painted so far, `panel` draws on it.

| Look | For |
| --- | --- |
| `BAR` | The bar with the pages, the corners, the buttons of the assistant |
| `SOLID` | The corner with the mode while orders use real money |
| `PANEL` | The order panel, which has more text and covers more |
| `SHEET`, `MENU` | Sheets, messages, menus and explanations, and what is being moved in a list |
| Lens, ruler | The chosen tab or word on its way, knobs. The ruler on a chart only bends at its edges, as prices have to stay at their height |

If the shaders don't work, everything is opaque and looks the same otherwise.

## Motion

Springs, a little quicker than Apple's, in `ui/motion.rs`. A new target takes over the current speed. Only what is painted moves: a button can be clicked where it ends up from the first frame on. Everything comes to rest within three quarters of a second, and then no frame is drawn until something changes. When animations are off in Windows, nothing moves.

- Sums that change their currency turn letter by letter, like the wheels of a counter (`ui/wheels.rs`). Both faces of a wheel are true sums and nothing is made up in between. What is beside them stays where it is, the curve bends into its other shape, and a second click turns everything around from where it is.
- Another page comes from the side where its tab is. One that lies deeper comes from farther away, while the page above it passes the user: it grows a little and fades. On the way back it is the other way around (`app/turn.rs`).
- The bar at the chosen row glides over to the next one, and its words grow stronger on the way. Another assistant is chosen at once; whether it is there is looked up without a word, and only said if it isn't.
- What is still on its way keeps its place with a grey bar, and a light passes over it about every second (`widgets::skeleton`). It is the only thing that moves until something arrives, and it stands still like everything else when animations are off.
- Everything that can be pressed gives way a little under the finger. A button that becomes available fades into its colour.
- A row stays lit while the pointer is on one of its own buttons, and so does what only shows under the pointer, such as `요약` of a filing.
- On `시장` the curve of the indicator before bends into the one that was chosen (`chart/bend.rs`), and the names of its values come with it. A curve of yields does the same.
- When other stocks are found, or in another order, rows that stay close go over to their places. Otherwise all of them are replaced where they stand, out of half their strength: rows that cross each other can't be read, and those that come from far away leave a hole. While a slider is held they are there at once, and its bars follow softly. A condition that comes unfolds from above and pushes the others down.
- Among words to choose from, the ground glides from one to the other and stretches on its way, and the strong letters go over. What the words are about comes in from the side of the new one while the old fades (`motion::swap`): news, filings, and the stocks to order. What stands beside the rows of `상세` follows the chosen one in the same way, and so does every dividend where there were only the last ones. All of a group lies further on than some of each, so it comes in from the right and goes back there. A curve or bars have a movement of their own instead, and bend or grow.
- A page that goes to a figure by itself scrolls there as it does for the keyboard. What comes to lie below the pointer on the way doesn't explain itself before the pointer moves, as nobody has pointed at it.
- The arrow of `새로 고침`, which `홈` and `계좌` have, turns from the click, or the key, until the amounts are newer than before. It ends every turn that it has begun, and gives up after 8 seconds. Only this takes longer than the rest.

## The order of stocks

`내 종목` on `계좌` and `관심 종목` on `홈` stand in the order that the user gives them, and both work alike (`app/lists.rs`). A stock is pulled to another place among those of its country, which it can't leave. A country is pulled by its name above or below the other one, with all of its stocks.

- **Nothing shows that before the pointer is there.** Then a grip stands in front of the name, and the name of a country lights everything that goes along with it. In `관심 종목` the first country has its name next to the title, so only the second one takes a line of its own. With only one country there is none to move.
- A click still opens a stock: pulling begins after 6 points. What is held lies on glass above the others and stays with the pointer, but hardly goes beyond the places that it may have. The others make room as soon as it is a little more than half over them, and a country needs no more than 130 points for that, however long the other one is.
- **Nothing has changed before it is let go.** `Esc`, another window and a sheet put it back. So does leaving the window, until the pointer comes back with it. At the upper and the lower edge the page goes on, and the wheel turns it meanwhile.
- Prices that come in change the numbers of what is held and nothing else, also where values decide the order. Nothing is explained while something is held, and then not before the pointer has moved.
- `Alt+↑` and `Alt+↓` move what has the focus, and the focus goes along. Once the screen has been touched the grips of the stocks are always there, and a finger pulls them only by these, as it scrolls the page anywhere else.
- `내 종목` is sorted by value until a stock is moved. From then on it stays as the user has seen it, in every account and with paper money as well: what is new comes last in its country, and what was sold has its old place when it is bought again. `평가금액순으로 정렬` next to the title lets the values decide again, and is only there as long as the user has an order of their own. Which country is first is a choice of its own in each of the two lists, and stays.
- All of this only changes what stands where on the screen. Nothing of it is sent to Toss.

## Real money

See [trading-safety.md](trading-safety.md) for the rules. On screen:

- Everything that can make an order says whose money it uses. The order panel starts with a line for it, titles and buttons say `실제 매수` or `모의 매수`, and the corner always shows the mode. That can be told apart without seeing any color.
- **Real money only moves by sliding.** Sending a live order, turning live trading on, and starting a live rule need a knob to be pulled to the other end. No click, double click or Enter key does it. With the keyboard it takes five presses of the right arrow key, and one that is held down counts once.
- **A live rule is confirmed like an order,** also a paused one that starts again. Its page has the rule as a sentence, what its order comes to (a bracket has two), and what the broker warns of. The knob can't be pulled before all of that is there, and there is none if something speaks against the rule.
- `모두 중지` and `Ctrl+Shift+X` work whenever there is something with real money to stop, whatever the mode and the account are, and above every sheet too.
- What goes on where nobody looks has a line above the lists of `매매`: one for the other mode, and one for each account that isn't on screen, with its name and how many orders and rules it has.
- The second click of a double click is ignored where something new has appeared under the pointer.
- Only the ticket that was asked for last is shown, once. One that comes after the user has asked for something else or has left changes nothing on the screen.

## Hidden amounts

The eye next to the total (`자산 숨기기`) and `Ctrl+H` hide how much the user has, for when somebody else can see the screen. They work at once, on every page and without a question. The choice is kept, and read before the first frame, so a start never shows what is hidden.

- **Hidden is whatever tells how much there is,** of real and of paper money: sums, cash, profits in money, dividends that have come or are expected, numbers of shares, what was paid for them, the sizes and fills of orders and rules, and the values of the curve and of bars. Names, market prices, what a single share pays, percentages, the prices of orders and rules, and the shape of the curve and of bars stay.
- **Nobody decides about something they can't read.** What is being typed into an order stays with its estimate, and so does everything in a sheet that asks for a decision. Messages stay as well, as they tell what has just happened.
- All amounts look the same, whatever color and weight the text around them has. Where a rate follows the sum of a profit, only the rate is left. Nothing moves, except for the one that follows another in the same line: a gap would tell how long that is. An account of any size gives the same picture, which `nothing_tells_how_much_there_is` checks at every stop of the tour.
- `format::own` writes all own amounts, so a new place hides them without doing anything for it. `in_full` lifts that for a sheet, `told` covers the amounts in what the engine or the user has written, and `drawn` is for places in a chart. Users write sums as they like (`5천만`, `천만원`, `10k`), so `told` rather covers too much: a hidden price does no harm. In a text a hidden amount is `••••`, which nobody sees: the dots keep the place, and `ui::frost` puts the blurred digits there at the end of a frame.
- An answer of the assistant is hidden as a whole if it has been told how much there is, by the setting for that or by the question itself, because it can repeat that in any words. Summaries of companies and filings are never told. Hiding changes what is seen and not what is sent.

## The assistant

See [ai.md](ai.md) for what it may do. It helps where the user already is, and is no chat:

- Until a tool is chosen, only the settings mention it.
- `AI 정리` is next to the name of a stock, `요약` at every filing, `내 종목 브리핑` above the news. The answer takes the place of what is below, and closing it brings that back. A question from anywhere is a sheet with the stock on screen as its subject. On `상세` each sentence has a sparkle under the pointer, which opens that sheet with the sentence as the subject, so that `이거 괜찮은 건가요?` is enough.
- Asking for the same again leads to the answer that is there already. One about the news or about everything that the user has is only good for the day on which it was asked for (`ai::is_current`).
- While it works, lines of text pulse where the answer will be, with the time and a button to cancel. The rest of the app stays usable. An answer that is ready elsewhere is a message that leads there, and a dot at the button.
- Every answer names the tool and its model, and says that it may be wrong and is no investment advice. The numbers behind a point are its sources.
- That name opens the models of the tool in use, like `모델` in the settings. What is chosen counts from the next answer on, and nothing is asked again because of it. An answer keeps the name of its own model, its version and its effort, followed by `다음부터 Opus 5.6` while the next one comes from another. Nothing says how good a model is.
- Answers are plain text. Only the addresses of the sources open, in the browser.
- In `종목 찾기` a sentence becomes conditions, and below it stands what of it couldn't. They take the place of the ones before, and `이전 조건으로` brings those back that somebody has put together.
- A sentence only fills in the rule form. The user checks it and creates the rule as always. What a live rule is confirmed with no longer changes: going on from the form ends the question, and an answer that comes later is ignored.

## Keyboard

| Keys | What they do |
| --- | --- |
| `Ctrl+1` to `Ctrl+7`, `Ctrl+Tab` | Another page |
| `Ctrl+F`, `Ctrl+K` | Find a stock. Where orders are made, only the stock changes |
| `G` | [Find a figure](#the-way-to-a-figure) on `상세` |
| `Ctrl+J` | Ask the assistant |
| `Ctrl+,` | The settings, also from a search or a question, which closes |
| The buttons at the side of a mouse, `Alt+←`, `Alt+→` | Back to where one was, and forward again. Each part of the markets and of the news, and each group that is opened there, is such a place, and looks as it was left |
| `Esc` | Close what is open, or go up from `상세` and `배당` |
| `F5`, `Ctrl+R` | Get everything again |
| `Ctrl+H` | Hide how much the user has, or show it again |
| `Ctrl+Shift+X` | Stop everything, in live mode or while something with real money is open |
| `Alt+↑`, `Alt+↓` | Move the stock or the country with the focus in `내 종목` and `관심 종목` |
| Arrows, `+`, `-` | Move and zoom the chart, move a slider, go through the stocks that were found |
| `Page↑`, `Page↓`, `Home`, `End` | Go through the stocks that were found by pages, and to the first and the last |

`Tab` reaches every control and scrolls to it, and passes over what only scrolls. In the table of the stocks that were found it stops at one row and its star, or nobody would get to what follows. A menu hands the focus back to its button. Each control has a name for screen readers, which the tests use as well. No button that orders has the focus by default.

## Looking at it without a window

The screen can be drawn into PNG files on Linux, with the real shader and made-up data:

```sh
VS_SHOTS=$PWD/shots VS_SCRIPT='page 종목; move 400 330; rest; shot chart' \
  cargo test -p vs-gui --lib -- --ignored --exact app::tests::pictures::pictures
```

`VS_SIZE` (`1360x860`), `VS_SCALE` (`1.5`), `VS_APPEARANCE` (`light`, `dark`), `VS_LANGUAGE` (`english`), `VS_HIDDEN` (`1`), `VS_TRADES` (`0` for the app [without trading](trading-safety.md#trading-is-off-for-now)) and `VS_WORLD` (`sample`, `empty`, `extreme`, `live`, `broken`) choose the window and the data. The commands are in `src/app/tests/script.rs`, and those that draw in `pictures.rs` next to it. Add a new state to the tour in `tour.rs`: then its contrast is measured, and it is checked that it comes to rest and keeps hidden amounts to itself. `everything` draws every stop of the tour, in the least window and without a script. Two versions of these pictures tell what a change has done to the screen. `time_for_a_frame` measures the processor time of every page at rest and while it scrolls, and `time_to_find_stocks` the same among as many stocks as there really are, also while a limit moves; run them with `--release`.
