# Trading safety

The app can spend real money. These rules come before convenience, speed and looks.

## Trading is off for now

`TRADES` in `crates/vs-gui/src/main.rs` is `false`, so the app that is built only reads the account. Everything that trades is still there and tested. Setting it to `true` brings all of it back.

- `vs-toss` refuses every command that could lead to an order, on paper as well: checking and confirming, live mode, making or starting a rule, a new start on paper. Orders and rules on paper stay as they are until trading is back.
- `vs-gui` has no page, tab, button or setting for it. The corner on the left shows the connection and leads to `설정`.
- The account on screen is the real one. Neither what is on paper nor what is held in the samples is shown instead of it if it can't be read.
- What was left at the broker goes on there, and the app goes on following it. Then `설정` says so and has `모두 중지`, which works as always, and so do canceling, pausing and deleting in `vs-toss`.

The tests run with trading on, apart from those whose names end with `while_trading_is_off`.

## For the app

1. **It starts in paper mode, every time.** Live mode isn't remembered.
2. **Two steps for every order.** `CheckOrder` returns a `Ticket` with the exact order, the estimated amount, warnings and blocks. `ConfirmOrder` takes only the number of the ticket, once, within 30 seconds. What is sent is what was shown. If the mode changed in between, the ticket is void. An order that can't leave within another 30 seconds, such as while the app waits for a token, isn't sent at all.
3. **Limits hold for every live order,** also those of rules: per order, per day and number per day. They are checked when the ticket is made and again right before sending, and for a rule when it is registered. Without an exchange rate, an order in dollars is blocked. Selling doesn't count toward the daily amount, but it counts toward the number.
4. **No order is sent twice.** Each carries a `clientOrderId`, saved before sending. If the answer is lost, the same request is repeated with the same id within ten minutes, or the state becomes `Unknown` and the user is told to look. An order that may exist is never replaced by a new one.
5. **Only reading is retried automatically.** Orders are never retried after an error that the server answered.
6. **`StopAll` always works,** and in every account: paper mode, all rules paused, open live orders of this app canceled. It says what it couldn't do, and goes on with that until nothing is left, also after a restart. It is in reach as long as live orders or rules are open or on their way in any account, in paper mode as well.
7. **Paper and live never mix.** Orders, rules and holdings of the two are kept apart, and the mode is visible wherever an order can be made.
8. **Live rules are registered at the broker** as conditional orders or strategies, so they work without this app. The user confirms them like orders, and is told that they go on after the app is closed: `CheckRule` returns a `RuleTicket` with what the order is really made for, the estimated amount, warnings and blocks, and the screen has nothing to pull before it is there. All of it is checked again when the rule is made.

## How the app does it

**Limits.** Their day runs from 8:00 to 8:00 in Korea, between the end of the American and the start of the Korean trading day, so that one American night is one day. An amount in dollars counts with the dearer of the buying and the middle rate, and a rate older than five minutes isn't used. A market order counts one percent more than it seems. Once an order is over, what was really paid counts. What a rule has bought counts with the rate of the moment at which the app learns of it, as the one of its registration can be a year old. That one is only used if nobody knows a newer one.

**Rules at the broker** order without asking the app. So each active one keeps its amount and one order of the limits free, and its order counts on the day on which it is made. Rules for 100 million won or more are refused: the broker wants such amounts confirmed, and a rule has no second step for that. Lower limits don't reach a rule that is registered already. The app names those that don't fit any more, and to start one again is to have it checked against the new limits.

Two things can still make the order of a rule larger than the limits: a sale has no highest price, and dollars may cost more won by then. The confirmation says so if 30% more for the shares or 10% more for the dollar would be enough for that.

**Sessions.** Market orders are only sent in regular sessions. Orders for an amount or for a part of a share only go to American regular sessions, until one hour before the end. Everything else that the broker wouldn't take at the moment is a block on the ticket, too.

**Lost answers.** An error page from something on the way to the broker counts as a lost answer, not as a refusal. The same request is repeated up to five times, never later than eight minutes after the first and never after a restart. Both clocks are looked at right before it leaves, as the computer may have slept. Then the app looks into the lists of the broker. An order or a rule that fits is the lost one, and the first if there are several: then somebody has made it again elsewhere, and the user is told. It has to be from the time in which the app has sent it, which ends 30 seconds after the last attempt, after a stop or after the next start. What was made later is something else even if it looks the same, so a stop leaves it alone. If nothing fits two minutes after the last attempt, the broker may have changed something about it. So a rule from that time with the same stock, side, number of shares and one of its prices, or a strategy with the same name, is taken for the lost one, as nobody else would stop it. It is shown as it is registered, and the user is told to check it. If there is only something less alike, the app tells the user to look at that instead of saying that nothing arrived, and a lost order goes on counting for the limits of the day. Without any of that it never arrived. From the first time that an order is sent until it is clear what became of it, nothing else is ordered for that stock, and as long as that isn't clear for a rule, no other one is made for its stock. Canceling and deleting may be repeated, as doing that twice does no harm.

**The journal.** Everything that may reach the broker is written to two files before it is sent, and isn't sent if that fails. If both are damaged, nobody knows what was spent, and live orders are blocked until the next 8:00.

**Lists** of the broker may lag behind what it has just done. So an order or a rule that isn't in one is asked for singly before the app concludes anything from that. The answer to that doesn't say whether a partly filled order is over. As orders are for one day, it counts as open until that ends. Of one that can't be read nothing is known, so it stays as it was, and the others are followed as always.

**Stopping.** What a stop is about is written down first, so that it goes on even if the app ends right after. Orders and rules that are on their way or whose answer was lost are taken back as soon as they turn up. What couldn't be canceled or deleted is tried again every 30 seconds, in every account of these keys, until the broker says that it is gone. Until then it is shown as open. Rules that the broker has paused go as well, as its app could start them again. One that was just being registered again stays away. A cancellation is only a request: if the exchange refuses it later, the order is shown as open again and the user is told. Orders and rules that were made elsewhere stay, and the app says how many there are.

**Several accounts.** One account is on screen, and what the app has left open in the others goes on. So the app follows those as well, every 30 seconds and right after it has done something there: it learns what became of the orders and rules, looks for lost ones, takes over what a rule orders and goes on with a stop. The screen says how many orders and rules there are and in which account, messages about them name the account, and all accounts share the limits.

- What was made elsewhere and the number of shares are only known for the account on screen. So a daily rule of another one isn't taken back when its shares change. It just doesn't order any more, like while the app is off.
- An account of other keys can neither be read nor stopped. What is left there is counted until its last day, the app says that it can only be canceled with the one of the broker, and a stop goes on when the right keys are back.
- An account is only known by its `accountSeq`. The documents don't say that two people never have the same one, so with the keys of somebody else an account may be taken for the one of before.
- Before the first connection nobody knows which account will be on screen. So everything that was open is shown, with the note that its state will be looked up.

**Pausing.** The API can't pause a rule. So the app deletes it at the broker and keeps it. To start it again is to register it anew, with all checks and only in live mode.

**The last order of a rule.** A rule may order at the very moment at which it is paused, deleted or stopped, and that order must not get lost.

- Nobody can read a conditional order once it is deleted. So the app looks at it right before each attempt, when that has nothing to wait for any more. If its condition is met, it isn't deleted: its order has an id in a moment, counts for the limits like any other, and is canceled if everything was stopped. If the broker answers that there is nothing to delete, the app looks once more, as the order may just have ended by itself.
- Only what this app has asked to delete gets the orders that look like its own. If somebody has deleted the rule elsewhere, they may have ordered the same by hand. So the app only says that there is such an order, and a stop leaves it alone. Equal rules that go together get one order each, if there are as many orders as rules.
- It can still order between that look and the deletion, which the broker takes nevertheless. So the app then looks through the orders for five seconds, for one with the content of the rule from just that time. Before that is over it doesn't say that the rule hasn't ordered, doesn't tell the user to order by hand, and doesn't register the rule again. A stop says at once what it has taken back, and that it still looks. If the lists are so late that the order only turns up within the next two minutes, it is taken for the one of the rule as well, and the user is told.
- A strategy can still be read after it is deleted or over, so there the app looks at what it has done until then. Before that it doesn't say that a rule has expired, as it may have ordered on its last day. One that is running at that moment can't be deleted. The user is told that it is still on, and a stop tries it again until it is gone. It may also have been deleted before its order had an id, or nobody can read it. Then the app looks for the order in the lists for two minutes.

Until that is clear, the rule is shown as paused with a note, can't be started or deleted, no other rule is made for that stock, and nothing is ordered on its side.

**Price rules** are conditional orders. The broker isn't told a direction, it waits until the price touches the one of the rule. So a rule whose condition is met already isn't made, and one that the price has passed on its way to the broker is taken back. The app finds that out with the first price from after the registration, even if that only comes after a restart. A rule that cuts a loss or takes a profit has an order for each end, both with a limit, as the broker takes no others there. Each has its own price, and the confirmation names both: the one of the loss would give a profit away. Neither may be above the price that starts it. The order would only wait then, and the broker has dropped the other end already. A limit may still not be filled in a market that moves fast, and then the shares have neither end. The documents don't say that the other one comes back, so the confirmation warns of it.

- A purchase at the market price could cost far more than it seemed, as the price can jump over the one that starts it, and the broker takes no highest price for a market order. So the app registers a limit instead: 5% above the price that starts the rule, or less if that would break the limits or if the exchange takes less today. The confirmation names it and says that the order may stay unfilled above it, and the rule is shown with it from then on. What is registered is never higher than what was confirmed. Purchases that older versions have registered without a limit go on as they are. The user is told once, and they get one when they are started again.
- A Korean exchange only takes prices within 30% of its last close. If the limit of a rule is outside of what it takes today, the confirmation warns, as an order that should cut a loss would be refused and nothing would stop the loss. On a day on which the price has already risen by about 24% when it starts a purchase, the limit of that one may be too high as well.

**Daily rules** are strategies of the broker, which go on every day, also while the app is off. A rule of the app is for one order. So its strategy only orders while there are as many whole shares as at the start: after its own order there are more or fewer, and after any other trade as well. The app deletes it as soon as its order has an id. If the broker doesn't do that, the user is told, the app tries it again with every look at the strategies, and its part of the limits stays taken, as it could order again.

- Every other change of the shares, by hand, by another rule or even by a part of a share, makes the app take the rule back, show it as paused and tell the user. While the app is off such a rule just doesn't order. So of several daily rules for one stock only the first one orders, and the confirmation says so.
- The documents don't say whether the broker counts parts of a share there, so the strategy only looks at whole ones. They don't say either whether an open order changes that number. If it doesn't, a rule orders although another order for the stock is still open.
- An order that nobody takes leaves the number as it is. Orders are for one day, so the strategy may make the same one again on the next trading day if the app hasn't deleted it by then. The same is true if other trades have brought the number back to where it was. The confirmation says so. Every order that the strategy makes until it is gone belongs to the rule: it is shown with its name, counts for the limits and goes with a stop. If one comes after the rule is over, the user is told.
- A purchase at the market price could cost far more than it seemed if its signal comes weeks later. So its strategy only orders up to a price that the confirmation names: at most 30% above the one of the start, and never so high that it breaks the limits, with the exchange rate of the start. That amount is what the rule keeps free. What is registered is never higher than what was confirmed, and if the number of shares has changed since, the rule has to be confirmed again. A sale isn't held back by a high price.
- Strategies that older versions have registered only looked at one direction. The app recognizes them by what they check, takes them back and tells the user.

**Paper.** There is a ledger for real prices and another one for samples, so the prices of one never touch the other. Where it isn't clear what would have happened at the exchange, the worse is assumed. Rules on paper only work while the app runs.

## For developers

- The public address of the API may only be reached by the running app, with the keys of its user. Tests start a fake server on `127.0.0.1`.
- No test, script or example contains a real key or account number.
- Secrets are kept in `Secret`, which can't be printed. Error texts from the server may be shown, requests and headers may not.
- Keys are stored with Windows Credential Manager. On Linux they live in memory only.

## What the app doesn't do

It never advises to buy or sell. Lists of notable stocks state facts with their source, such as a rank by turnover.
