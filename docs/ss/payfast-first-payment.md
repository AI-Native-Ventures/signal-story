# PayFast first payment: findings from the sandbox spike (P3-T03)

Status: the spike script and its offline tests are built. **No question below has been proven on the PayFast sandbox yet.** No sandbox credentials existed when this was written, and this run made no contact with PayFast. Every answer says "Not yet proven on the sandbox" and gives the exact command that proves it. Where PayFast's public material answers a question, it is quoted and labelled "documented, not proven".

Later PayFast tasks (P3-T21 checkout, P3-T22 ITN, P3-T24 refunds, Phase 4 add-ons and retries) read this file. Until the answers are filled in, they must not assume any of them. Flip each "Not yet proven" to Yes or No only with a recorded fixture or pasted command output as evidence.

## What exists

| Piece | Where | State |
| --- | --- | --- |
| Spike script | `scripts/ss/payfast-sandbox-spike.mjs` | Built, offline tests pass |
| Offline tests | `scripts/ss/payfast-sandbox-spike.test.mjs` | Pass |
| Signature vector (from the Rust tests) | `crates/buzz-relay/src/ss/p3/pay/fixtures/signature_vector.json` | Committed |
| First payment ITN | `crates/buzz-relay/src/ss/p3/pay/fixtures/itn_first_payment.json` | Not recorded yet |
| Recurring ITN | `crates/buzz-relay/src/ss/p3/pay/fixtures/itn_recurring.json` | Not recorded yet |
| Failed ITN | `crates/buzz-relay/src/ss/p3/pay/fixtures/itn_failed.json` | Not recorded yet |
| Refund response | `crates/buzz-relay/src/ss/p3/pay/fixtures/refund_response.json` | Not recorded yet |

The four recorded fixtures are written by the script itself, scrubbed, when the person runs it against the sandbox. They are not hand-made, because a made-up ITN would pass for evidence it is not.

## How the script keeps secrets and the live merchant safe

- It refuses (exit code 2, `refusing: not the sandbox`) unless `SS_PAYFAST_HOST` is unset or exactly `sandbox.payfast.co.za`. Any other value is refused, including `www.payfast.co.za`, `api.payfast.co.za`, other letter case, a port, or a longer host that merely starts with the sandbox name.
- API calls go to `api.payfast.co.za` only with `testing=true`; every URL passes one check before any request.
- Merchant id, key and passphrase come only from the environment variables below, typed by the person. They are never read from a file, printed or written.
- The signed checkout form has to carry the merchant key to the PayFast page. `serve` starts two separate listeners, both bound to `127.0.0.1`. The ITN listener (`SS_SPIKE_PORT`) is the only port you tunnel, and it has no route that returns the form, whatever Host header or source address a request carries. The checkout page has its own port (`SS_SPIKE_CHECKOUT_PORT`) and sits behind a random path generated on each run and printed only in your terminal. The form is held in memory and never written to disk.
- What this guarantees: a tunnel pointed at the ITN port cannot reach the key, and nothing without the printed checkout URL can fetch it. What it does not guarantee: if you tunnel the checkout port, or share the printed checkout URL, the key is exposed. Do neither. The script refuses to start if both ports are set to the same number.
- Evidence is never overwritten or dropped. Every ITN and every refund response is saved to its own file: `itn_first_payment.json`, then `itn_first_payment.2.json`, `.3.json` and so on (same for `itn_recurring`, `itn_failed` and `refund_response`). The scrubbed ITN summary or refund answer is printed before the file is written, so a failed write cannot lose it.
- Everything printed or written passes a scrubber and a second check. Tokens become `00000000-0000-4000-8000-000000000000`, any run of 13 to 19 digits (spaced or dashed too) is removed, the merchant id, key and passphrase are removed in raw and encoded form, and buyer details become the sample buyer (Ada, ada@example.test).
- The sandbox merchant details must be the sandbox account's own. The script cannot tell a live merchant from a sandbox one by its id, so the person must paste sandbox details only.

## Owner's run steps

You need: a PayFast sandbox merchant account (merchant id, merchant key, a passphrase set in its Integration settings), the sandbox buyer account PayFast gives you for test payments, and a public https tunnel to your Mac (any tunnel tool; it only has to forward to a local port).

1. Open a terminal in the repo root. Type the values in yourself (nothing here is saved to any file).

   macOS:

   ```
   read -s SS_PAYFAST_SANDBOX_PASSPHRASE; export SS_PAYFAST_SANDBOX_PASSPHRASE
   read -s SS_PAYFAST_SANDBOX_KEY; export SS_PAYFAST_SANDBOX_KEY
   read -s SS_PAYFAST_SANDBOX_MERCHANT_ID; export SS_PAYFAST_SANDBOX_MERCHANT_ID
   export SS_SPIKE_PORT=8787
   export SS_SPIKE_CHECKOUT_PORT=8788
   export SS_PAYFAST_NOTIFY_URL=https://YOUR-TUNNEL-HOST
   ```

   Windows PowerShell:

   ```
   $env:SS_PAYFAST_SANDBOX_MERCHANT_ID = Read-Host "merchant id"
   $env:SS_PAYFAST_SANDBOX_KEY = Read-Host "merchant key"
   $env:SS_PAYFAST_SANDBOX_PASSPHRASE = Read-Host "passphrase"
   $env:SS_SPIKE_PORT = "8787"
   $env:SS_SPIKE_CHECKOUT_PORT = "8788"
   $env:SS_PAYFAST_NOTIFY_URL = "https://YOUR-TUNNEL-HOST"
   ```

2. Point your tunnel at `http://127.0.0.1:8787` (the ITN port only, never 8788) and use its https address as `SS_PAYFAST_NOTIFY_URL` (the host only, no path).
3. Run the commands under each question below. Commands are written with `./bin/node` (the pinned Node 24 on the Mac); on Windows use `node` from Node 24 instead.
4. Fixtures are written to `crates/buzz-relay/src/ss/p3/pay/fixtures/` by default. Use `--out SOME_FOLDER` for experiments you do not want to keep. A re-run never replaces a fixture; it adds a numbered one beside it (delete the extras you do not want to commit). Commit only fixtures that the script wrote, and run `./bin/node --test scripts/ss/payfast-sandbox-spike.test.mjs` before committing: it fails if any fixture holds a card-like number, a real token or your merchant id.
5. Paste the script's own summary lines (they hold no secrets) under each question's Evidence heading, and change "Not yet proven" to Yes or No.

Environment variables used: `SS_PAYFAST_SANDBOX_MERCHANT_ID`, `SS_PAYFAST_SANDBOX_KEY`, `SS_PAYFAST_SANDBOX_PASSPHRASE`, `SS_PAYFAST_NOTIFY_URL`, `SS_PAYFAST_SANDBOX_TOKEN` (adhoc and fetch only), `SS_PAYFAST_HOST` (leave unset), `SS_SPIKE_PORT` (the ITN listener, tunnel this), `SS_SPIKE_CHECKOUT_PORT` (the checkout page, never tunnel this).

## The seven questions

### 1. Does one checkout charge 300.00 now and 500.00 on the billing date?

Checkout values: `amount=300.00`, `recurring_amount=500.00`, `billing_date=2026-12-25`, `frequency=3`, `cycles=0`, `subscription_type=1`.

Answer: **Not yet proven on the sandbox.**

Documented, not proven: no page of PayFast's own documentation could be read in this run (the developer site renders with scripts and returned no text). A third-party summary of the subscriptions API lists a subscription update call that takes `cycles`, `frequency`, `run_date` and `amount`, which suggests a subscription holds one recurring amount and one next run date. Source: https://artifacts.apis.io/payfast/openapi/payfast-subscriptions-api-openapi.yml (API Evangelist, not PayFast).

Prove it:

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs plan
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario first --notify-tag first
```

Open the printed checkout URL (`http://127.0.0.1:8788/checkout/` followed by a random string, printed each run), continue, pay with the sandbox buyer. The listener prints one line per ITN. Then read the subscription (copy the token from the sandbox dashboard's subscriptions list into `SS_PAYFAST_SANDBOX_TOKEN`):

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs fetch
```

Pass test (all three): the first ITN has `amount_gross` 300.00; `fetch` shows the stored amount for the next run is the 500.00 figure and the run date is 2026-12-25; the ITN on the billing date has `amount_gross` 500.00. If the sandbox date is past 2026-12-25 when you run this, repeat with `--billing-date` set to tomorrow, leave `serve` running (or restart it on the day with `--expect recurring`), and record the day's ITN.

Evidence: not recorded yet.

### 2. What do the first and the next ITN carry, and how is the recurring payment linked back?

Fields to read from the recorded ITNs: `token`, `amount_gross`, `payment_status`, `m_payment_id`, `pf_payment_id`, plus anything else the sandbox sends (`billing_date`, item fields).

Answer: **Not yet proven on the sandbox.**

Documented, not proven: the existing Colony code (`crates/buzz-relay/src/payfast.rs`) already treats an ITN that carries a `token` as a subscription event and reads `m_payment_id` as our reference. Its recurring test fixture is written by hand, not recorded, so it proves the parser, not what PayFast really sends.

Prove it: the two `serve` runs in question 1 write `itn_first_payment.json` (first) and `itn_recurring.json` (run the billing-date listener with `--expect recurring`). The script prints for each ITN: payment status, gross amount, `m_payment_id`, `pf_payment_id`, whether a token is present, whether our signature check passed, and what PayFast's validate endpoint answered. Open both fixtures and answer: does the recurring ITN repeat our `m_payment_id`, or carry only the token? If only the token, we link recurring payments to a business through `token` stored at the first payment.

Evidence: not recorded yet.

### 3. Is debit order a usable payment method on the merchant?

Answer: **Not yet proven on the sandbox.** Until it is proven, the default is `payfast.debit_order_enabled=false` and `payfast.card_enabled=true`, and the Pay screen draws only card.

Documented, not proven: nothing retrievable in this run.

Prove it:

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario first --notify-tag debit
```

Open the checkout page and look at which payment methods the PayFast sandbox page offers for a subscription with a different first amount. Repeat once with `--payment-method` set to each method code the sandbox account lists in its dashboard under payment methods. Record: methods shown, and whether a debit order payment completes and produces an ITN with a token.

Evidence: not recorded yet.

### 4. Can an ad-hoc amount be charged against the token? Which call, which auth?

Answer: **Not yet proven on the sandbox.**

Documented, not proven (third-party OpenAPI summary, API Evangelist, not PayFast's own page): `POST /subscriptions/{token}/adhoc` on `api.payfast.co.za`; body `amount` (integer, ZAR cents, required), `item_name` (required, up to 100 characters), `item_description` (optional, up to 255 characters). Auth is four headers: `merchant-id`, `version` (`v1`), `timestamp`, and `signature` (MD5 over the headers and body fields plus the passphrase, sorted by name). Sandbox calls add `testing=true`. Source: https://artifacts.apis.io/payfast/openapi/payfast-subscriptions-api-openapi.yml and https://apis.io/apis/payfast/payfast-subscriptions-api/.

Prove it, once against a token from the first scenario (a subscription token) and once against a token from the tokenise scenario (tokenisation only, `subscription_type=2`):

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario tokenise --notify-tag token
```

Pay, copy the new token from the sandbox dashboard into `SS_PAYFAST_SANDBOX_TOKEN`, then:

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs adhoc --amount-cents 1000 --item-name "Extra pack"
```

The script prints the HTTP status, time taken and the scrubbed response. Pass test: HTTP 200 and a success body, and a new ITN arrives for 10.00 (leave `serve` running). Run it for both token kinds and write down which one works. The script signs the body with the amount as text, which matches the third-party description.

Evidence: not recorded yet.

### 5. Refunds: full and partial card refunds, response shape, time to settle

Answer: **Not yet proven on the sandbox.**

Documented, not proven (same third-party source): `POST /refunds/{id}` creates a refund and `GET /refunds/{id}` reads one. Body: `amount` (integer, ZAR cents, must not exceed the original payment), `reason` (up to 255 characters), `acc_type` (`current` or `savings`, for non-card refunds), `notify_buyer` (0 or 1). Response `data.response` carries `id`, `payment_id`, `merchant_id`, `refund_amount`, `status` (example COMPLETE) and `created`. The same source says: **"Refunds are not available in sandbox mode."** It also leaves partial refunds and timing unstated, and shows the amount in cents in the request but in rand in the response. Source: https://artifacts.apis.io/payfast/openapi/payfast-refunds-api-openapi.yml and https://apis.io/apis/payfast/payfast-refunds-api/.

If that note is right, the sandbox cannot prove refunds and the answer can only come from a live PayFast call, which is locked (standing order: production is locked until the owner confirms twice). The spike still runs the call so the sandbox's answer is recorded either way.

Prove it (use the `pf_payment_id` from a recorded first payment ITN, printed in the summary line):

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs refund --payment-id PF_PAYMENT_ID --amount-cents 5000
./bin/node scripts/ss/payfast-sandbox-spike.mjs refund-status --refund-id REFUND_ID_FROM_THE_RESPONSE
```

The script prints the scrubbed answer and a line `refund id (for refund-status --refund-id): ...` with the id to paste into `refund-status`. Refund ids stay readable; payment tokens never do. The script tells them apart by field name, in refund calls only: a uuid under `id`, `payment_id` or `refund_id` is kept, any uuid anywhere else and anything under a `token` key is replaced. A refund response holds no subscription token, but read a refund fixture before committing it.

Run again with the full amount for a full refund (use a second test payment, or the sandbox may refuse a second refund on the same payment). Each call is saved to its own file (`refund_response.json`, then `refund_response.2.json`), holding the HTTP status, the time the call took and the scrubbed body. Time to settle is the gap between the `created` time and `refund-status` reporting settled; `refund-status` prints its own timestamp each time you run it.

Until proven live, P3-T24 must treat refund timing and partial support as unknown and must keep refunds behind the Needs-a-person flow.

Evidence: not recorded yet.

### 6. Can notify_url differ per payment, and does the merchant-level URL also fire?

Answer: **Not yet proven on the sandbox.**

Documented, not proven: nothing retrievable in this run. (The checkout form does carry a `notify_url` field, and the existing Colony code sends one per payment; whether PayFast honours it over the dashboard setting is the open point.)

Prove it: in the sandbox dashboard Integration page set a merchant-level ITN URL to your tunnel plus `/itn?tag=merchant`. Then make two payments with different per-payment URLs (the fixtures land side by side as numbered files, and each records its own URL path):

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario tokenise --notify-tag a
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario tokenise --notify-tag b
```

Each fixture records the path PayFast called (`request.path`, for example `/itn?tag=a`). Pass test for per-payment: payment a produces an ITN at `/itn?tag=a` and payment b at `/itn?tag=b`. Pass test for "merchant URL also fires": a second ITN for the same payment arrives at `/itn?tag=merchant`. Both ITNs for one payment are saved, because every ITN gets its own file.

Evidence: not recorded yet.

### 7. Which buyer field is required: email_address, or can cell_number be used instead?

Answer: **Not yet proven on the sandbox.**

Documented, not proven: nothing retrievable in this run.

Prove it with three checkouts:

```
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario first --buyer email
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario first --buyer cell
./bin/node scripts/ss/payfast-sandbox-spike.mjs serve --scenario first --buyer none
```

For each, open the page and note whether PayFast shows the payment page, asks the buyer for the missing detail, or rejects the form with an error. Pass test for "cell_number can replace email": the `cell` run reaches the payment page without asking for an email and the payment completes with an ITN. Record the exact PayFast message for `none`.

Evidence: not recorded yet.

## Decision table

Fill the right column after the questions above are answered. Until then the first row of "Now" applies.

| Question 1 (different first amount) | Question 4 (ad-hoc on a token) | Decision |
| --- | --- | --- |
| Not yet proven | Not yet proven | **Now:** build neither path as final. P3-T21 builds the checkout builder behind one function so either option fits, and P3-T20 stores the PayFast token on the subscription row. The settings default `payfast.debit_order_enabled=false` stands. |
| Yes | Yes, on a subscription token | **Option A:** one subscription whose first amount differs (amount 300.00 now, recurring_amount 500.00 on billing_date). Add-ons and retries use the ad-hoc call on that same token. |
| Yes | No on a subscription token, yes on a tokenisation token | **Option B:** tokenisation plus server-driven charges, because add-ons and retries need a token that accepts ad-hoc charges. |
| No | Yes on either token | **Option B:** take the first payment as a tokenisation checkout (`subscription_type=2`), then our server charges the recurring amount on the billing date with the ad-hoc call. We own the schedule. |
| No | No | Stop. Neither option can charge a different first amount and later amounts. Bring the finding to the owner before any payment design is built (the fallback is a first charge at the full recurring amount with the difference credited, which changes the quote screens). |

What each option changes later:

- Option A: the billing date is PayFast's job. P3-T22 must match each recurring ITN to the subscription by token (see question 2). Retries and cancellations use the subscription API.
- Option B: we run a billing job on the 25th through ClockPort. We own retries, dunning and the failure path. More server work, more control over the first amount.

## Findings from reading the existing Colony code (no PayFast contact)

These came from reading `crates/buzz-relay/src/payfast.rs`, not from the sandbox:

- `api_request` adds a body field to the signature only when the JSON value is a string. The ad-hoc and refund calls send `amount` as an integer, so that code would sign without the amount. P3-T21 and P3-T24 must convert every body value to text before signing (the spike script does).
- The incoming ITN signature keeps empty fields and the outgoing checkout signature skips them. The spike signer has the same two rules and a test for each against the vector.
- The postback and source-address gates (see the module comment) are not part of the spike: a tunnel hides PayFast's address, so the spike checks the signature and the postback only. P3-T22 keeps all three.

## What was NOT verified in this run

- Anything about PayFast's behaviour. No request reached PayFast, sandbox or live.
- That the third-party API descriptions quoted above are current or match PayFast's own pages.
- That the checkout form the script builds is accepted by the sandbox page (the field order and signature rules match the Colony code and its tests, which also have not been run against a real merchant in this task).
- The script's real network paths (`serve` postback, `adhoc`, `fetch`, `refund`, `refund-status`) were exercised only against stub responses.
- Behaviour on Windows. The script uses only Node built-ins and path helpers, but no Windows machine was used.
