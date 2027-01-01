# Trading safety

The app can spend real money. These rules come before convenience, speed and looks.

## For the app

1. **It starts in paper mode, every time.** Live mode isn't remembered.
2. **Two steps for every order.** `CheckOrder` returns a `Ticket` with the exact order, the estimated amount, warnings and blocks. `ConfirmOrder` takes only the number of the ticket, once, within 30 seconds. What is sent is what was shown. If the mode changed in between, the ticket is void.
3. **Limits hold for every live order,** also those of rules: per order, per day and number per day. They are checked when the ticket is made and again right before sending. Without an exchange rate, an order in dollars is blocked. Selling doesn't count toward the daily amount, but it counts toward the number.
4. **No order is sent twice.** Each carries a `clientOrderId`, saved before sending. If the answer is lost, the same request is repeated with the same id within ten minutes, or the state becomes `Unknown` and the user is told to look. An order that may exist is never replaced by a new one.
5. **Only reading is retried automatically.** Orders are never retried after an error that the server answered.
6. **`StopAll` always works:** paper mode, all rules paused, open live orders of this app canceled. It says what it couldn't do.
7. **Paper and live never mix.** Orders, rules and holdings of the two are kept apart, and the mode is visible wherever an order can be made.
8. **Live rules are registered at the broker** as conditional orders or strategies, so they work without this app. The user confirms them like orders and is told that they go on after the app is closed.

## For developers

- The public address of the API may only be reached by the running app, with the keys of its user. Tests start a fake server on `127.0.0.1`.
- No test, script or example contains a real key or account number.
- Secrets are kept in `Secret`, which can't be printed. Error texts from the server may be shown, requests and headers may not.
- Keys are stored with Windows Credential Manager. On Linux they live in memory only.

## What the app doesn't do

It never advises to buy or sell. Lists of notable stocks state facts with their source, such as a rank by turnover.
