# WhatsApp outreach (official Cloud API)

Task C3-WA-RELAY-1. This is the contract between the relay, the `colony` CLI and the
desktop UI (C3-WA-UI-1). A company (a community, host-bound like every other relay API) has
one or more WhatsApp Business numbers. Each number is its own row with its own sealed
secrets, webhook URL, pause state and daily cap on new chats. Each number paces itself, so the
numbers send in parallel.

The relay is the only place that calls the Graph API. Secrets (access token, app
secret) are sealed with the relay KEK, never logged, never returned, never sent to agents.

Graph version lives in one constant: `GRAPH_API_VERSION` in
`crates/buzz-relay/src/whatsapp/graph.rs`.

## Who may do what

| Action | Owner/admin | Agent (owned by owner/admin, or Outreach channel member) | Other members |
| --- | --- | --- | --- |
| connect, disconnect, add or remove a number, pause or resume one number | yes | no | no |
| change daily cap, sync templates | yes | no | no |
| approve, reject, edit or drop batch rows | yes | no | no |
| `send_now` on an approved test batch (at most 3 rows) | yes | no, never | no |
| add or undo an opt-out or never-contact entry | yes | no | no |
| check, mark delivered, or resend an unknown send | yes | no | no |
| create batch | yes | yes | no |
| take approved messages that still wait out of the queue (`remove_queued`) | yes | yes, it only shrinks what is sent | no |
| send a message (free text in the window, follow-up template) | yes, sent at once | yes, but only as a DRAFT | no |
| approve, edit or reject an agent draft | yes | no | no |
| send a template to a NEW chat outside a batch | yes (counts to cap) | no, use a batch | no |
| read status and templates | yes | yes | yes (no secrets, no numbers) |
| read contacts, inbox, batches, drafts, threads | yes | yes | no |

The agent column covers two kinds of caller, and neither can approve or send on its own:

- **An agent owned by the owner or an admin.** The relay reads `users.agent_owner_pubkey`,
  which it records from the verified NIP-OA auth tag when the agent authenticates, and checks
  that this owner is a current owner or admin of the company. No channel membership is
  needed, so it does not matter where the owner asks from (a DM with Scout works). Display
  names are never used. It works for already connected numbers with no reconnect. An agent
  owned by a plain member, by someone outside the company, or by nobody is refused, and an
  agent loses access when its owner is demoted.
- **An active member of the company's private `Outreach` channel.** The relay creates the
  channel on connect (private, owner and admins added). Adding an agent with the normal
  channel member flow still works and is the only way for an agent that has no recorded owner.

## HTTP (NIP-98 authed, same as `/discovery/search`)

HTTP is used only where an event cannot work: secret intake, and role filtered reads of
relay owned private tables (opt-out state and phone numbers must not fan out as events
to every member).

### `POST /api/whatsapp/connect` (owner/admin)

```json
{ "accessToken": "...", "phoneNumberId": "...", "wabaId": "...", "appSecret": "..." }
```

The relay checks the token against Graph (`GET /{phone-number-id}?fields=display_phone_number,verified_name,quality_rating,status`),
stores the token and app secret sealed, points the number's webhook at
`https://<relay host>/hooks/whatsapp/<connectionId>` (override callback URI plus a random
verify token), subscribes the app to the WABA, creates the Outreach channel if missing and
syncs approved templates. Response: the status object below. Errors carry `code`:
`whatsapp_not_configured` (503, relay has no KEK), `whatsapp_invalid_input` (400),
`whatsapp_token_rejected` (502), `whatsapp_graph_unavailable` (502),
`whatsapp_already_connected` (409, disconnect first).

`connect` is for the first number. A company that already has a number gets `409
whatsapp_already_connected`: further numbers go through `numbers/add`.

### `POST /api/whatsapp/disconnect` (owner/admin)

Removes the webhook override of every number, deletes all the sealed secrets, clears the number
of every contact. History stays. Response: status object. To remove one number use
`numbers/remove`.

### `POST /api/whatsapp/numbers/available` (owner/admin)

```json
{ "wabaId": "optional", "wabaIds": ["optional", "..."], "accessToken": "optional" }
```

Lists the numbers Meta shows for a WhatsApp account (`GET /{waba}/phone_numbers`). Without
`wabaId` it lists every account that already has a number in Colony, using the stored key. With
`wabaId` it lists that account, using `accessToken` when given, else the stored key of an
existing number (of that account when there is one). `wabaIds` lists up to 20 accounts in one
call (and may be combined with `wabaId`; repeats are dropped). With several accounts asked for,
an account Meta refuses is listed with `"numbers": []` and an `"error": { "code", "message" }`
of its own while the others are answered; one account asked for alone fails the request as
above. An empty body is the same as `{}`.

```json
{ "accounts": [{ "wabaId": "123", "numbers": [{
  "phoneNumberId": "998947009973995", "displayPhoneNumber": "+27 61 534 0627",
  "verifiedName": "Horizon Systems", "quality": "RED", "status": "CONNECTED",
  "ready": true, "connectionId": "uuid or null" }] }] }
```

`ready` is true when the number runs on the Cloud API and its status is `CONNECTED`.
`connectionId` is set when the number is already in Colony. `quality` is `GREEN`, `YELLOW`, `RED`
or `null`, never `UNKNOWN`. When Meta refuses the account (the system user has no access to it)
the answer is `502` with code `whatsapp_waba_not_visible` and a plain message saying Colony's
Meta key cannot see that account and the system user needs access in Meta Business Settings. A
refused or expired key is `whatsapp_token_rejected`. This endpoint never answers `404`: a desktop
treats a `404` as a relay that does not know numbers yet.

### `POST /api/whatsapp/numbers/add` (owner/admin)

```json
{ "wabaId": "123", "phoneNumberIds": ["998947009973995", "..."], "accessToken": "optional", "appSecret": "optional" }
```

Adds up to 20 numbers of one account. Without `accessToken` or `appSecret` the key and the app
secret of an existing number are reused (of that account when there is one), sealed again for each
new number under its own connection id. Per number the relay reads the number from Graph, stores
the row, points that number's webhook at its own URL, and subscribes the app to the account once
per request. After the numbers it syncs that account's templates. Each number is its own step: a
failure rolls back only that number's row and the others stay.

```json
{ "results": [
  { "phoneNumberId": "998947009973995", "ok": true, "connectionId": "uuid" },
  { "phoneNumberId": "123", "ok": false, "code": "whatsapp_number_already_connected", "message": "That number is already in Colony." } ] }
```

Every result also carries `templatesCopied` and `templatesFailed` (integers, 0 for a number that
was not added). A new number is usually its own WhatsApp account with no templates and no payment
method. When the account has no approved template after the sync, the relay asks Meta to copy
the approved templates of the account of the company's oldest number into it
(`POST /{dest_waba}/migrate_message_templates`, at most 500) and syncs again. The counts are
Meta's; a refused call counts every template it tried as failed. A copy failure never fails the
add. All numbers added in one request share the account, so they report the same counts.
After the add the relay also reads the account's health (see the status object), so a number
without a payment method is held at once.

Per number codes: `whatsapp_number_already_connected`, `whatsapp_token_rejected`,
`whatsapp_graph_unavailable`, `whatsapp_internal`. Request level errors are the same as
`connect` (`whatsapp_not_configured`, `whatsapp_invalid_input`).

### `POST /api/whatsapp/numbers/remove` (owner/admin)

```json
{ "connectionId": "uuid" }
```

Clears that number's webhook override and deletes only that row. Contacts that talked to it lose
their number (the next message takes one by the rules below), the number's issues go with it and
the message history stays as it was. The company's other numbers are untouched. Response: status
object. An unknown id is `404 whatsapp_number_not_found`.

### `POST /api/whatsapp/query`

Body `{ "what": "<name>", ... }`. Every response is JSON.

| `what` | extra fields | roles | result |
| --- | --- | --- | --- |
| `status` | none | any member | status object |
| `templates` | `refresh` (bool, owner/admin only), `connectionId` optional | any member | `{ "templates": [Template] }`. With `connectionId`: exactly that number's account's templates with their own status, category, language and title, plus `connectionId` (an unknown number is `404 whatsapp_number_not_found`). Without it: the merged list (one entry per name and language), each entry with `numbers: [{ connectionId, status }]` for the numbers whose account has it (a number that is not listed does not have it). A rename is kept per name and language, so it shows on every number. `refresh` syncs every connected account |
| `batches` | `state` optional | owner/admin, Outreach member | `{ "batches": [BatchSummary] }` |
| `batch` | `batchId` | owner/admin, Outreach member | `BatchDetail` |
| `queue` | `batchId` optional | owner/admin, Outreach member | `{ "queued": n, "groups": [{ "industry", "vertical", "queued" }] }`: approved batch messages still waiting to be sent, grouped by the industry and vertical of their lead, largest group first. Messages whose contact has no lead record are the group `No lead record`. More than 5000 waiting messages are refused: name one batch |
| `drafts` | `limit` | owner/admin, Outreach member | `{ "drafts": [Message + to, params] }` pending agent drafts, oldest first |
| `safety_check` | `identities: [{kind: "phone"|"email"|"domain", value}]` | any member | `{ "matches": [{kind, value}] }` for caller-provided active suppressions only |
| `suppressions` | `limit` | owner/admin | `{ "suppressions": [Suppression], "businessStops": [BusinessStop] }` |
| `unknown_sends` | `limit` | owner/admin | `{ "unknownSends": [Message] }` whose result needs an owner decision |
| `contacts` | `limit`, `before`, `counts` | owner/admin, Outreach member | `{ "contacts": [Contact], "nextCursor": string \| null }`, plus the count fields below when `counts` is true |
| `inbox` | `limit` | owner/admin, Outreach member | contacts whose latest inbound message has no reply yet |
| `call_closers` | none | owner/admin, Outreach member | `{ "closers": [{ "pubkey", "role", "name" }] }`: the people a lead can be given to for its call (owners and admins, then Outreach channel members; never an agent; at most 200). `name` is `null` without a profile name |
| `designers` | none | owner/admin, Outreach member | `{ "designers": [{ "pubkey", "role": "agent", "name" }] }`: the agents a website design can be given to (agents that are members of the Outreach channel; never a person; at most 200). `name` is `null` without a profile name |
| `design_next` | none | the designer (an Outreach agent) | CLAIMS the oldest `approved_for_design` contact given to the caller, atomically, and answers `{ "contact": { "id", "phone", "businessName", "website", "address", "category", "city", "googleMapsUrl", "designBrief" } }` (`null` fields where the lead record holds nothing), or `{ "contact": null }` when nothing waits. A contact whose claim is older than 30 minutes can be claimed again; a failed one cannot until the owner asks again; at most 3 claims |
| `design_host_next` | none | the designer | the same for the oldest approved `design_ready` contact waiting to be put online (`designBrief.canvasUrl` is the design to host) |
| `thread` | `waId`, `limit`, `includeHeld` (rows still waiting for a batch approval are left out unless true, so an older app never labels them approved) | owner/admin, Outreach member | `{ "contact": Contact, "messages": [Message] }` with live delivery state |

`thread` lists every message of the conversation except dropped rows, including rows of a batch that
is still pending. A `held` or `ready` row reads `state: "queued"` (with `awaitingApproval: true` for
rows of a pending batch) and a `skipped` row reads `failed` with its reason in `errorText`, so the
state is always one of `draft rejected queued sending sent delivered read failed unconfirmed`.
`Contact.displayName` is the WhatsApp profile name, else the name given on the batch row
(`rows[].name`, only when the contact has none), else the number in E.164 form.

### Paging and counting `contacts`

The list is ordered by the contact's latest activity, newest first (`GREATEST(last_inbound_at,
last_outbound_at, created_at)`, then `waId`, both descending), so paging is total and stable.
Every field below is additive: an older desktop that sends neither request field and ignores the
new response fields behaves exactly as before, and a newer desktop must tolerate an older relay
that omits `nextCursor` and the count fields (treat a missing `nextCursor` as the last page and
missing counts as "not available").

Request fields (only for `what: "contacts"`):

- `limit`: page size, clamped to 1 to 200 (default 50).
- `before`: optional opaque cursor, the `nextCursor` of the previous page. Absent means the first
  page. Treat it as a string you only echo back. A cursor the relay did not issue is refused with
  `400` and `before is not a cursor this relay issued`; it never falls back to the first page.
- `counts`: optional boolean, default `false`. When `true`, the answer also carries true stage
  counts over every contact of the community, not over the page.

Response fields:

- `nextCursor`: always present for `contacts`. A string when more contacts follow this page,
  `null` on the last page.
- Only when `counts` is `true`:
  - `stageCounts`: object mapping a stage string (the same values `Contact.stage` takes for the
    caller, so the `queued` stage only appears for a desktop that advertised the queued-stage
    capability) to its number of contacts. A stage with no contacts is absent.
  - `failedNotContacted`: contacts whose stage is `none` and whose latest outbound message state
    is `failed`.
  - `totalContacts`: contacts counted. It equals the sum of `stageCounts`.
  - `countsTruncated`: `true` when the community has more than 50,000 contacts. The counts then
    cover the 50,000 most recently active contacts and every number is a floor.

The counts use the same stage derivation as the list (desk facts, linked leads, customer records
and the capability projection), so a count equals what paging through the whole list would show.
Counting reads the whole contact list in chunks, so ask for it when a view needs totals, not on
every poll. If counting fails the request fails; partial counts are never returned.

Every `Contact` (in `contacts`, `inbox` and `thread`) carries `outreachStatus`, one of
`waiting_for_approval` (a row of a pending batch, nothing approved), `queued` (approved, not sent),
`sent` (a row reached Meta), `replied`, `opted_out` or `none`, plus `awaitingApproval` and
`hasSentOutbound` booleans. A contact whose only row is `held` is never `sent`.

Status object:

```json
{
  "connected": true,
  "connectionId": "uuid",
  "displayPhoneNumber": "+27 ...",
  "verifiedName": "Horizon Labs",
  "quality": "GREEN",
  "phoneStatus": "CONNECTED",
  "dailyNewChatCap": 30,
  "newChatsSentToday": 4,
  "sendingPaused": false,
  "pauseReason": null,
  "ownerPaused": false,
  "ownerPausedBy": null,
  "ownerPausedAt": null,
  "issues": [{ "code": "quality_red", "message": "...", "at": "2026-10-29T08:00:00Z", "connectionId": "uuid" }],
  "outreachChannelId": "uuid",
  "templatesSyncedAt": "2026-10-29T08:00:00Z",
  "templates": [],
  "webhookUrl": "https://host/hooks/whatsapp/uuid",
  "numbers": [{
    "connectionId": "uuid", "displayPhoneNumber": "+27 ...", "verifiedName": "Horizon Labs",
    "wabaId": "123", "quality": "GREEN", "phoneStatus": "CONNECTED", "sending": true,
    "pauseReason": null, "pauseDetail": null, "newChatsSentToday": 4, "templatesApproved": 6,
    "dailyNewChatCap": 30, "newChatsLeftToday": 26 }]
}
```

`numbers` lists every number, oldest first. `quality` is `GREEN`, `YELLOW`, `RED` or `null`, never
`UNKNOWN` (Meta's word for a number that is not rated yet), here and in the singleton below.
`sending` is false while the number is stopped, and then `pauseReason` is `owner` (the owner paused
this number, or paused everything), `token` (the key was refused), `payment` (Meta needs a
payment method: the account's health report says blocked with error 141006 or 131042, or a send
was refused with 131042), `meta` (any other account level block or refusal) or `quality` (RED),
with plain text in `pauseDetail`. `templatesApproved` is how many approved templates the number's
WhatsApp account has; 0 means the number cannot send a template yet. `newChatsSentToday` counts the
number's new chats since the start of the day in Africa/Johannesburg.

The top level fields keep their meaning for desktops that know one number: `connectionId`,
`displayPhoneNumber`, `verifiedName`, `quality`, `phoneStatus` and `webhookUrl` describe the first
number that can send, else the oldest. `sendingPaused` is true only when the owner paused all
sending or no number can send, and `pauseReason` then says why (the oldest number's reason when
every number is stopped). `newChatsSentToday` is the company total and `dailyNewChatCap` the sum
of the caps of the numbers that can send (the sum over every number while none can send, and the
company's own setting while no number is connected). `numbers` is additive, so a desktop that predates it ignores it; a desktop that
reads it must treat a relay without it as one number made of the singletons.

`issues[].code` is one of `token_expired`, `number_disconnected`, `quality_yellow`,
`quality_red`, `template_paused`, `webhook_failing`. The codes `token_expired`,
`number_disconnected`, `quality_yellow` and `quality_red` belong to one number and carry its
`connectionId`; one entry exists per code and number, so number B's reading never replaces or
clears number A's. Sending stops by itself, for that number only, on `quality_red`.
`ownerPaused`, `ownerPausedBy` and `ownerPausedAt` describe the active company wide manual
owner/admin pause ("Pause all sending"). They are additive so installed desktop clients safely
ignore them. `sendHealth` (additive, owner/admin only) describes the first number with a Meta
refusal or a RED stop and carries that number's `connectionId`.

Template: `{ title, name, proposedTitle, titleCustom, language, category, status, body, slots,
buttons: [{type, text}], wabaIds: ["123"] }`. Templates belong to a WhatsApp account. A template
listed by several accounts shows once (by `name` and `language`), and `wabaIds` names the accounts
that have it.

* `title` is the Colony display title. **Agents and the UI show and use the title.** `name` is
  the Meta template name (`hl_vb`): it stays the send key and belongs in a details view only.
* When a template is first synced its title defaults to the first six words of the body with the
  `{{n}}` slots left out (falls back to the Meta name with spaces). An owner or admin can rename it;
  a renamed title (`titleCustom: true`) survives every later sync, an untouched default follows the body.
* An agent can propose a better title; it shows as `proposedTitle` and changes nothing until an
  owner or admin renames (which clears the proposal).
* Anywhere a template is named (batch `template`, send `template.name`, rename `template`) the
  relay accepts the Meta name or the title (case insensitive, same language). An ambiguous title
  (two templates share it) is refused: use the Meta name.
* `body` keeps `{{1}}` style slots; `slots` is the highest slot number.
* `buttons` keeps each template's buttons from Meta (quick replies included) on every sync.

Contact: `{ waId, e164, displayName, leadId, ownerPubkey, threadRootEventId, lastInboundAt,
windowOpen, windowClosesAt, optedOut, paused, pauseReason, unanswered, businessOutreachStopped,
businessStopReason, numberId, fromNumber }`. `numberId` is the connection id of the number the
contact talks to and `fromNumber` that number as people see it; both are `null` for a contact
with no number yet (or whose number was removed). Both are additive. The two business-stop fields are additive booleans/text: installed desktops
ignore them, while the safety UI can show an active business-wide stop. A business with only a
legacy `inbound reply received` row and no linked active opt-out returns `false` and `null` for
these fields. If a linked contact has an active opt-out, that legacy row stays an active stop until
a later inbound opt-out upgrades its stored reason.

Suppression: `{ id, identityKind: "phone"|"email"|"domain", identityValue, scope:
"opt_out"|"never_contact", reason, matchedRule, source, createdAt, undoneAt }`.
`BusinessStop` is `{ businessId, sourceWaId, reason, matchedRule, createdAt }`.

Message: `{ id, waId, direction: "in"|"out", kind: "text"|"template"|"media"|"button", text,
templateName, state: "draft"|"rejected"|"queued"|"sending"|"sent"|"delivered"|"read"|"failed"|"unconfirmed",
errorCode, errorText, eventId, senderPubkey, createdAt, sendsAt }`. `text` is the current text (after an owner edit).
`sendsAt` is an ISO time, set only for an approved row waiting to go out (otherwise `null`): the
moment the owner released it with `send_now`, else the start of the next send window for a new
chat (the pacing gap and the daily cap can still delay it a little), else the next sender pass.
Older apps ignore it.

A message that carries media also has `media` (additive; older apps ignore it):
`{ type: "image"|"video"|"audio"|"voice"|"document"|"sticker"|"location"|"contacts",
state: "stored"|"pending"|"failed"|"gone"|"none", url, mime, size, opaque, caption, filename,
animated, error, canRetry, description }` plus `latitude`, `longitude`, `name`, `address` for a
location and `contacts: [{ name, phones }]` for a contact card. `url` is set when `state` is
`stored`; it is a file on the company's own media host, read with the same member authorization as
any other file. `none` means there is nothing to download (location, contact card). `failed` with
`canRetry: true` offers Retry; `too_large` and a missing media id cannot be retried; `gone` means
Meta no longer has the file. `opaque: true` means the exact bytes were kept as a download because
the media checks refused them, so show a file card, not a picture. `description` is one plain
sentence for agents (`Customer sent a sticker`); the same `thread` query is what `colony whatsapp
thread` prints.

BatchSummary: `{ batchId, status: "pending"|"approved"|"rejected"|"completed",
createdBy, template, language, rows: {total, ready, sent, failed, dropped}, createdAt }`.
BatchDetail adds `rows: [{ idx, to, leadId, params, preview, state, skipReason, sendsAt }]`
(`sendsAt` as on Message) and `materialLinks`.

Polling the `thread` query is how the UI sees delivery state; the Colony message event
for an outbound message is immutable.

`safety_check` is deliberately narrower than the owner safety ledger. It canonicalizes at most
500 caller-supplied candidate identities and echoes only the values that match an active
suppression. It never reveals a suppression reason, source, or an identity the caller did not
submit. Discovery and list preparation use it before creating outreach work.

## Webhook `GET|POST /hooks/whatsapp/{connectionId}`

* `GET`: `hub.mode=subscribe`, `hub.verify_token`, `hub.challenge`. Echoes the challenge
  only when the token matches the stored verify token (constant time).
* `POST`: body capped at 256 KiB. `X-Hub-Signature-256: sha256=<hex>` is the HMAC of the raw
  body with the app secret, compared in constant time; wrong or missing signature is `401`
  and nothing is stored. Messages are deduped by WhatsApp message id.
* The company is bound from the request host, then the connection id must belong to it. Each
  number has its own URL and its own sealed app secret, and a payload whose
  `metadata.phone_number_id` names another number is ignored.
* Inbound messages record the receiving number on the message and move the contact to it: the
  latest inbound message wins, so a reply leaves from the number the business last wrote to.
* A phone, quality, name or account update names the WhatsApp account, so the relay reads again
  every number of that account in the company (and no number of another account).
* **Inbound media.** Every inbound type is kept, never reduced to a placeholder: `image`, `video`,
  `audio` and `voice`, `document` (with file name), `sticker` (with `animated`), `location`
  (coordinates, name, address) and `contacts` (names and numbers, at most ten cards). Reactions
  are not messages and are ignored; a button or list reply is the reply text; anything else is
  `[unsupported message]`. For a file, the Meta media id, MIME type and caption are stored on the
  message row (`whatsapp_messages.media`), and the relay downloads the bytes with the connection's
  token while the webhook is open (20 s at most), then keeps them in the company's own media store
  (host bound, 25 MiB cap, metadata stripped from JPEG and WebP, kept as a plain download when a
  media check refuses the bytes). The Colony message carries a `wa-media` tag (`kind`, `state`)
  and, once stored, an NIP-92 `imeta` tag and a markdown link in its text. A download that does
  not finish leaves a durable record (`media_state = pending`, `media_attempts`,
  `media_retry_at`): the sender loop retries it, 30 s doubling to 1 h, eight times, then marks it
  `failed` for the owner to retry. A file Meta no longer has (404, or code 100) is `gone`; a file
  over the cap is `failed` with `too_large`. When a file arrives after its message was posted, one
  follow-up message in the thread adds the link (`wa-media-of` names the message). The access
  token is never logged, and it is only sent to Meta's media hosts.

## Events (member signed commands, handled by the relay)

**Kind block.** This feature owns actions `47048` to `47055` (seven used: `47048` to `47054`) and,
if relay-signed heads are ever needed, `30660` to `30667` (none used today). `47046` and `47047` are
reserved for the business profile and team computer actions. Co-founder mode owns
`30670` to `30679` and `47060` to `47069`. A compile-time assert in `kind.rs` keeps the
WhatsApp kinds inside `47048..=47055`.

The commands are requests, not stored events: the relay validates them and records the
result in its own tables (batch, message and contact rows), and posts a short notice in the
Outreach channel (`batch_pending`, `batch_approved`, ...). They carry no `h` tag (the CLI sends
none). The ingest result `message` carries the plain refusal reason when an event is
rejected (`restricted: ...` or `invalid: ...`); a repeat of an idempotent command is
accepted with a `duplicate: ...` message. Content is JSON, `"v": 1`.

### `47048` `KIND_WHATSAPP_BATCH` (owner/admin or Outreach member)

```json
{
  "v": 1,
  "batchId": "uuid chosen by the sender",
  "template": "intro_offer",
  "language": "en",
  "rows": [
    { "to": "+27821234567", "leadId": "uuid or null", "name": "optional contact name", "params": ["Thabo", "Horizon Labs"] }
  ],
  "materialLinks": ["https://..."],
  "note": "optional text for the approver"
}
```

The relay validates the template (approved, slot count matches), normalises numbers to E.164,
re-renders every preview itself and stores the batch as `pending`. A pending batch never sends.
Opted-out, paused, never-contact, or business-wide-stopped numbers are refused at create time
with a clear reason per row. Business-wide stops come from a linked opt-out, an unrecognized
stored reason, or a legacy reply row with a linked active opt-out. Unknown reasons remain
fail-closed.
Maximum 500 rows. Re-sending the same `batchId` is an idempotent no-op.

### `47049` `KIND_WHATSAPP_BATCH_DECISION` (owner/admin only): decides a batch OR one draft

```json
{
  "v": 1,
  "batchId": "uuid",
  "decision": "approve" | "reject" | "send_now",
  "dropRows": [3, 7],
  "editRows": [{ "idx": 2, "params": ["Naledi", "Horizon Labs"] }]
}
```

Edits and drops apply to a pending batch only, before the decision. Approve makes the
remaining rows `ready`. Reject is final.
Before approving, the relay refreshes the template list from Meta (falling back to the last sync if
Meta does not answer). If the batch's template is gone or no longer approved the approval is refused
with `template_missing: ...`, the batch stays `pending`, nothing is sent, and the Outreach channel
gets a `template_missing` notice. Reject the batch and prepare a new one.

`send_now` (owner/admin only, never an agent, owned or not) releases an ALREADY APPROVED batch
that has at most 3 rows in total (dropped rows count): a test, not a blast. Its `ready` rows skip
the 08:00 to 18:00 Africa/Johannesburg window and the pacing gap and are sent at the next sender
pass (every 5 seconds), all of them in one pass. Nothing else relaxes: each row is still at most
one Graph send (at-most-once), still counts to the daily new-chat cap (and waits when the cap is
used up), is still skipped for an opted-out or paused contact, and nothing goes while sending is
stopped (quality RED). It takes no `dropRows` or `editRows`. Refused with the plain reason for a
batch that is pending, rejected or completed, unknown, larger than 3 rows, or with no row left
waiting. A repeat keeps the first release moment. The relay marks released rows durably in
`whatsapp_messages.send_after` (the release time); the sender treats a set value as the release
flag. The Outreach channel gets a `batch_send_now` notice. Older apps never send it and ignore
`sendsAt`.

`remove_queued` takes approved messages that still wait (`ready`) out of the queue. It is the
one decision that is not owner/admin only: it can only shrink what will be sent, so every caller
that may prepare a batch may send it (an agent only while its WhatsApp access is not revoked).

```json
{ "v": 1, "decision": "remove_queued", "keep": ["Furniture", "Locksmith Businesses"] }
```

Exactly one of `keep` (these stay, every other waiting message goes), `remove` (these go) or
`"all": true` names the messages; `batchId` optionally narrows the command to one approved batch.
A name is the industry or the vertical of the lead exactly as the `queue` read shows it, in any
letter case; `No lead record` names the messages without a lead. A name that matches no waiting
message refuses the whole command (`invalid: no waiting message is in: ...`) and nothing changes,
so a mistyped name in a keep list cannot empty the queue. Removed rows become `skipped` with the
reason `removed from the queue by ...`; the sender never reads them again and nothing puts them
back (prepare a new batch instead). A row the sender claimed in the same moment is left alone, so
the answer `removed N waiting message(s); M stay queued: ...` counts what really left. The
Outreach channel gets a `queue_removed` notice when at least one row left.

To decide one agent draft (see `47050`) send `draftId` instead of `batchId`:

```json
{ "v": 1, "draftId": "<message id>", "decision": "approve" | "reject",
  "text": "edited text (text draft only)", "params": ["edited", "params (template draft only)"] }
```

Approve can be one tap in the thread (no edit fields). Approval re-checks every send rule at that
moment (opted out, never-contact, business-wide stop, paused, quality stop, 24 hour window for
free text, one message in a row); a
refused approval leaves the draft pending with the plain reason. A draft can be decided once: a
repeat is answered `duplicate: this draft was already decided`.

### `47050` `KIND_WHATSAPP_SEND_REQUEST` (owner/admin or Outreach member)

```json
{ "v": 1, "requestId": "uuid", "to": "+27821234567", "text": "..." }
```

or `"threadRoot": "<hex event id>"` instead of `to`, and `"template": { "name", "language", "params" }`
instead of `text`. Rules the relay enforces:

1. Contact opted out, never-contact, business-wide-stopped, or paused: refused with the reason.
2. `text` only inside the 24 hour window after the contact's last inbound message.
3. Outside the window only a template. A template to a NEW chat needs an approved batch,
   unless the sender is owner/admin (then it counts to the daily cap).
4. More than one outbound message in a row without a reply is refused (`one message at a time`).
5. Quality RED or paused connection: refused.

**Who approves what (owner decision, 29 Oct):** approving a batch approves ONLY the first message
of each row. EVERY later outbound message from an agent (reply inside the window, follow-up
template, files, links) is a DRAFT: the request is stored with state `draft`, mirrored into the
contact's thread with tags `wa-draft` and `wa-msg` (the message id), and the answer is
`draft pending approval: <id>`. A draft never reaches Graph; the sender only reads `queued` and
`ready` rows. An owner or admin approves, edits or rejects it with `47049`. A message the owner or an
admin sends themselves is the approval: it is `queued` and sent at once. One draft at a time per
contact (a pending draft counts toward rule 4). Free text still only inside the 24 hour window.

The request is stored durably and sent by the relay worker. `requestId` is the idempotency
key: one request is at most one Graph send.

### `47051` `KIND_WHATSAPP_SETTINGS` (owner/admin; agents may only propose a title)

```json
{ "v": 1, "dailyNewChatCap": 30 }
{ "v": 1, "numberCap": { "connectionId": "uuid", "dailyNewChatCap": 30 } }
{ "v": 1, "sendingPaused": true }
{ "v": 1, "numberPause": { "connectionId": "uuid", "paused": true } }
{ "v": 1, "syncTemplates": true }
{ "v": 1, "templateTitle": { "template": "hl_vb", "language": "en", "title": "Voice note offer", "propose": false } }
```

Cap range 0 to 1000. Takes effect immediately. Default 30 for a number added later.
`numberCap` is sent on its own (owner/admin) and sets ONE number's cap; an unknown
`connectionId` is refused. The older company field `dailyNewChatCap` (older desktops and
`colony whatsapp cap N`) sets that cap on EVERY number.
`sendingPaused` is sent on its own to pause or resume all WhatsApp sending.
`numberPause` is sent on its own (owner/admin) to pause or resume ONE number; the other numbers
keep sending, and the rows of a contact that talks to the paused number wait for it. A contact
talks to a number once a message came in from it or a message to it may have arrived (a failed
send does not count); a contact with no conversation has no number, so its first message goes
from whichever sending number has the fewest new chats today. Migration 0078 repaired the
contacts that migration 0074 had tied to the company's first number without a conversation.
An unknown `connectionId` is refused. It is audited like the company wide pause, with the
number as the object.
`templateTitle` with `propose: false` renames (owner/admin only, max 80 characters, kept across
syncs). With `propose: true` any owner, admin or Outreach member can suggest a title; nothing
changes until an owner or admin renames. A `template_title_proposed` notice is posted in Outreach.

### `47052` `KIND_WHATSAPP_CONTACT_UPDATE` (owner, admin, their agents such as Scout, Outreach members)

```json
{ "v": 1, "waId": "27821234567", "stage": "call_booked" }
{ "v": 1, "waId": "27821234567", "label": "Plane Tree Hotel" }
{ "v": 1, "waId": "27821234567", "label": null }
{ "v": 1, "waId": "27821234567", "retryMedia": "<message id>" }
{ "v": 1, "waId": "27821234567", "stage": "ready_to_call",
  "callBrief": { "link": "https://preview.example/acme", "note": "Wants the booking page first.", "assignee": "<hex pubkey>" } }
{ "v": 1, "waId": "27821234567", "callBrief": { "link": null } }
{ "v": 1, "waId": "27821234567", "stage": "approved_for_design",
  "designBrief": { "note": "Open since 1998", "links": ["https://facebook.com/acme"], "designer": "<hex pubkey of an agent>" } }
{ "v": 1, "waId": "27821234567", "designApprove": true }
{ "v": 1, "waId": "27821234567", "designReady": { "canvasUrl": "https://claude.ai/artifact/<id>" } }
{ "v": 1, "waId": "27821234567", "designFailed": { "reason": "Design is not available" } }
{ "v": 1, "waId": "27821234567", "designHosted": { "siteUrl": "https://acme.signalstory.co.za" } }
{ "v": 1, "waId": "27821234567", "designHostFailed": { "reason": "Domain not set up" } }
```

`retryMedia` (sent on its own) restarts the download of an inbound file whose download gave up
(`state: "failed"`, `canRetry: true`); the sender loop picks it up on its next pass. A file marked
`too_large` or `gone`, or another contact's message id, is refused or reports nothing to retry.

Sets the contact's pipeline stage and/or its label (owner's name, shown instead of the WhatsApp
profile name; `null` clears it; 1 to 120 characters). Same access as replying (`Access::can_send`);
a plain member is refused. A stage a person may set: `contacted`, `replied`, `wants_call`,
`approved_for_design`, `design_ready`, `ready_to_show`, `shown`, `ready_to_call`, `call_booked`,
`quote_sent`, `client`, `no_thanks`. `stopped` and `not_on_whatsapp` are facts and are never
accepted; a contact that opted out or is not on WhatsApp refuses a stage change.

`ready_to_call` sits between `wants_call` and `call_booked` and means the preparation for the call
is done. It is only ever set by hand: no WhatsApp event or record moves a contact there. A newer
tap or reply does not pull the contact back out of it, and a call booked afterwards moves it on.

`callBrief` is what the person who phones the business needs. Each field is absent to leave it
alone, `null` to clear it, or a value: `link` (a full `http` or `https` address, at most 2000
characters), `note` (at most 2000 characters, line breaks kept) and `assignee` (hex pubkey of a
person from `call_closers`; an agent, a plain member and a stranger are refused). It can be sent
with a stage, with a label or on its own, at any stage. The stage, the label and the brief are
stored in one write: when any part is refused, nothing changes. When the call is given to
someone new, or the lead becomes `ready_to_call` while a person already has it, the relay posts a
`call_assigned` notice in Outreach that mentions that person (`p` tag) and names the contact
(`wa-call` tag). Nobody is told about their own change.
Every change is appended to the audit log (`whatsapp_contact_updated`). Marking `call_booked`
also adds a `CallBooked` milestone (kind `47069`) to the contact's customer record when
co-founder mode is on, the record exists and the caller may write it; the milestone is named by
the command, so a retry never adds a second one.

**Stage** (computed by the relay, returned on every Contact): `none`, `queued`, `contacted`,
`replied`, `wants_call`, `approved_for_design`, `design_ready`, `ready_to_show`, `shown`,
`ready_to_call`, `call_booked`, `quote_sent`, `client`, `no_thanks`, `stopped`,
`not_on_whatsapp`. Some of these were added after apps were installed that cannot read them, so the
relay names them only to a caller that asks, with `capabilities` on the query:
`whatsapp-outreach-stage-queued` (otherwise `queued` reads `none`),
`whatsapp-outreach-stage-ready-to-call` (otherwise `ready_to_call` reads `wants_call`) and
`whatsapp-outreach-stage-design` (otherwise the four design stages read `wants_call`). The list
and the counts use the same projection.
Order of precedence: opted out (`stopped`, or `no_thanks` when the reason is `no_thanks`); latest
send failed with Meta `131026` (`not_on_whatsapp`); a manual stage unless a newer fact implies a
strictly later stage; then derived, latest first: `client` (customer record is a client, or the
linked lead is won), `quote_sent` (record has QuoteDrafted/QuoteAccepted), `call_booked` (record
has CallBooked), `no_thanks` (lead lost), `wants_call` (tap on the template's first quick-reply
button), `replied`, `contacted`. Opt-out reasons are stored as `stop` or `no_thanks`; older rows
(`asked to stop`) read as `stopped`.

Additive Contact fields: `stage`, `stageSetBy` (`auto` or the setter's hex pubkey),
`stageChangedAt`, `lastContactedAt`, `lastReplyAt`, `label`, `profileName`, `lastOutboundState`
(`sent`, `delivered`, `read`, `failed` or null), and, when the contact is linked to a lead,
`businessName` and `website`. `displayName` is the label when one is set. `callBrief` is `null`
until a link, a note or a person is set, else `{ "link", "note", "assigneePubkey", "updatedBy",
"updatedAt" }`. `designBrief` is `null` until the contact enters the design flow, else
`{ "note", "links", "designer", "requestedAt", "startedAt", "attempts", "failedReason",
"canvasUrl", "readyAt", "approvedAt", "approvedBy", "hostStartedAt", "hostAttempts",
"hostFailedReason", "siteUrl", "hostedAt" }` (times are unix seconds, keys are hex).

#### Design pipeline (website design for a lead)

Ladder, in order: `none`, `queued`, `contacted`, `replied`, `wants_call`, `approved_for_design`,
`design_ready`, `ready_to_show`, `shown`, `ready_to_call`, `call_booked`, `quote_sent`, `client`.
The four design stages are only ever set by a person or by the design commands below: no fact
implies them. A newer reply or tap never pulls a lead back out of them; a call booked after
`shown` moves it to `call_booked`; an opt-out still wins.

1. **Ask.** A person moves a lead to `approved_for_design` with `designBrief`:
   `designer` (required: the hex pubkey of an AGENT that is a member of the Outreach channel,
   from the `designers` query), `note` (optional, at most 4000 characters, line breaks kept) and
   `links` (optional, up to 8 full `http` or `https` addresses of at most 500 characters).
   Stage and brief are stored in one write; when any part is refused nothing changes. Sending it
   again (a new brief, "Try again" or "Redo") replaces the brief and RESETS the run: claim,
   tries, failure, canvas, approval and hosting are cleared. The relay posts a `design_requested`
   notice in Outreach that mentions the designer and says to run `colony whatsapp design next`.
2. **Design.** The designer claims the oldest lead given to it (`design_next` query, CLI
   `design next`). Only the assigned designer may claim, finish or fail a run. `designReady`
   (`canvasUrl` must be `https://claude.ai/artifact/<id>` or `https://claude.ai/code/artifact/<id>`)
   needs a claimed lead and moves it to `design_ready` with the canvas, the ready time and the
   claim cleared, and posts `design_ready` mentioning the owners and admins. `designFailed`
   (`reason`, at most 500 characters) keeps `approved_for_design`, clears the claim, stores the
   reason and posts `design_failed`; a failed lead is not claimable again until a person sends
   `approved_for_design` again.
3. **Approve.** `designApprove: true` (sent on its own; owners and admins only, never an agent)
   on a lead that is `design_ready` and has a designer and a canvas. Stores who and when, starts
   a fresh hosting run and posts `design_host_requested` mentioning the designer ("run colony
   whatsapp design host-next"). It is refused when the design is already approved, unless the
   last hosting failed (the owner's "try again").
4. **Host.** The designer claims the oldest approved lead (`design_host_next` query, CLI
   `design host-next`; the brief carries the `canvasUrl`). `designHosted` (`siteUrl`, `https`
   only) moves the lead to `ready_to_show` with the site and posts `site_live` mentioning the
   owners and admins. `designHostFailed` (`reason`) keeps `design_ready`, clears the claim and
   posts `design_host_failed`; it is not claimable again until the owner approves again.
5. **Show.** `shown` is set by hand.

Notices are relay-signed top-level messages in Outreach with the tags `wa-notice` (the notice
name), `wa-design` (the contact) and `p` for each person or agent mentioned. Every design step
(`designApprove`, `designReady`, `designFailed`, `designHosted`, `designHostFailed`) is sent on
its own and is audited (`whatsapp_contact_updated`).

Nothing stalls and nothing is lost (a reconciler runs every 30 seconds; every timer is a stored
timestamp, so a relay restart changes nothing):

* A request nobody claimed for 10 minutes tells the designer again; a claim open for 30 minutes
  is released and tells the designer again. The designer is told at most 3 times in all, and
  claims are limited to 3.
* When the third try runs out of time the relay stores `failedReason`
  "Designer did not finish after 3 tries" and posts `design_failed`. Hosting has its own counters
  and ends with "Designer did not finish hosting after 3 tries" and `design_host_failed`.
* A notice that could not be posted stays queued on the contact and is tried again every minute
  (at most 10 tries); the stored state is never rolled back for a notice.

### `47053` `KIND_WHATSAPP_SAFETY_ACTION` (owner/admin only)

```json
{ "v": 1, "action": "never_contact_add", "waId": "+27821234567", "reason": "owner privacy request" }
{ "v": 1, "action": "never_contact_undo", "waId": "+27821234567" }
{ "v": 1, "action": "opt_out_undo", "waId": "+27821234567" }
```

The action is written to a durable suppression ledger and every effective add or undo is appended
to the audit log as `whatsapp_outreach_safety_changed`. A never-contact decision immediately
skips queued rows for that number, is checked by batch/list creation and direct-send preflight,
and is checked again by the final atomic lease claim. An opt-out undo retains history. It does not
remove a `contact opted out` business row created by a linked opt-out; the legacy-reply fallback
is active only while its linked contact opt-out remains active.

### `47054` `KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY` (owner/admin only)

```json
{ "v": 1, "action": "check_status", "messageId": "uuid", "confirm": false }
{ "v": 1, "action": "mark_delivered", "messageId": "uuid", "confirm": true }
{ "v": 1, "action": "resend", "messageId": "uuid", "confirm": true }
```

`check_status` records that the owner reviewed the relay's last known state. It does not invent a
provider result or send anything. `mark_delivered` changes only an unresolved `unconfirmed` row.
`resend` leaves that original row unconfirmed and creates exactly one new queued message after an
explicit confirmation. A repeat resend is rejected rather than creating another replacement.
Every recovery action is audited as `whatsapp_unknown_send_recovery`.

## Account health

On every phone refresh (every 30 minutes and on a webhook account update) and when a number is
added or connected, the relay reads `GET /{waba}?fields=health_status` and applies it to that
number only. The account entity and the number's own phone entity count; another number's entity
never does. An entity `BLOCKED` with error 141006 or 131042 holds the number as `payment`; any
other `BLOCKED` error holds it as `meta` with Meta's description in `pauseDetail`; `LIMITED` and
`AVAILABLE` do not hold it. These holds belong to the health read alone: they clear by
themselves when Meta reports the account available again, and a refused send's hold, a RED stop
or the owner's pause is never cleared by it. A read that fails changes nothing. The relay never
asks for `primary_funding_id` (it needs BSP status).

## Sending, pacing, cap

* Approved batch rows send between 08:00 and 18:00 Africa/Johannesburg. Every number paces
  itself: it spreads its OWN remaining cap over the rest of the window, one new chat every
  `seconds left / (its cap - its sent today)` seconds (deterministic jitter per row, clamped to
  20 to 360 seconds), using its own count for the day and the time of its own last new chat. The
  numbers send in parallel. A number never starts more new chats than its own daily cap (a new
  chat is a template send to a contact with no open window), and a number at its cap takes no
  new chat today; a cap of 0 stops that number's new chats. Unsent rows roll to the next day
  automatically. The owner's `send_now` on an approved batch of at most 3 rows skips the window
  and the gap (see `47049`); the cap still holds.
* Replies and follow-ups inside an open window are not capped and are not paced, but an agent's
  reply or follow-up waits for its own owner/admin approval (draft) before it is sent.
* An owner or admin can set `sendingPaused` through the settings command. The relay stores that
  manual source as `owner paused`, records who paused and when, and appends an audit entry.
  Quality RED, automatic account incidents and an expired key have independent pause sources,
  and they belong to ONE number: a RED reading, a Meta refusal (131042 and the other account
  level codes) or a refused key stops only the number it happened to, and the other numbers keep
  sending. Recovering one of those sources cannot clear an active owner pause, a reading of one
  number never clears another number's stop, and clearing the owner pause cannot resume sending
  while another source remains active. The company counts as paused only when the owner paused
  everything or no number can send.
* **Which number sends a row.** A contact has at most one number (`numberId`): it is set when its
  first message is claimed and moves to the receiving number on every inbound message. A row for
  a contact with a number goes only from that number, and waits while that number is paused (it is
  never moved to another number, because the 24 hour window belongs to the number the customer
  wrote to). A row for a contact without a number goes from the sending number with the MOST new
  chats left today (its cap minus its sent today) whose WhatsApp account has the row's template
  approved, among the numbers whose own pacing allows a new chat now; a tie goes to the oldest
  number. A template only leaves from a number whose account has it: a template that no connected
  account has, or that the contact's own number lacks, is skipped with a reason. The claim records
  the number on the message and on the contact in one transaction. The cap and the pacing gap are
  per number.
* One row = at most one Graph send. A row moves `ready -> sending -> sent`. A crash between
  the Graph call and the record leaves it `sending`; after the lease expires it becomes
  `unconfirmed` and is NEVER resent automatically. The owner is told in the Outreach channel and
  must explicitly check, mark delivered, or confirm one new replacement through `47054`.

## Buttons and opt-out

A tap on a template quick-reply button arrives from Meta as a `button` (or interactive reply)
message. The relay treats it as the contact's reply: the button text becomes the message text in
the thread, it opens the 24 hour window and wakes the owning agent like any reply.

Inbound opt-outs are deterministic phrase data, not an AI classification call. English,
Afrikaans, Zulu and Xhosa recognize bare `STOP`, `unsubscribe`, `no thanks`, and their
unambiguous equivalents, including a complete phrase inside a longer reply. The matching rule is
stored with the contact-scoped opt-out. The Afrikaans, Zulu and Xhosa lists need native-speaker
review before a wider language rollout.

An ordinary inbound reply updates that contact's service window and one-message fence only. It
does not create a business-wide stop. A linked opt-out creates the business-wide stop, so every
current and future number linked to that business is skipped and refused by the final atomic lease
claim. A `contact opted out` business row is separate from the contact-scoped opt-out, so an owner
can audit or undo a number's opt-out without releasing that row. Legacy `inbound reply received`
rows remain stored and are inert only when no linked contact has an active opt-out. If an old collision
left a linked opt-out beside that legacy row, the row remains a business stop; a later inbound
opt-out upgrades its stored reason without changing its original timestamp. A reply that contains
both an opt-out and a complaint or legal signal still opts out and raises an owner notice.

An owner or admin can add a never-contact phone entry with a reason, then undo it later. The
schema supports phone, email and domain identities so later channels can share the ledger without
a migration. Discovery saves and list preparation use the privacy-limited safety preflight to skip
matching candidates before outreach work is created. A Meta block or spam error code on send
pauses the contact and posts a notice in the Outreach channel.

## Outreach channel

One private channel named `Outreach`. Each contact has ONE thread:

* Root: relay signed kind 9 message, tags `h`, `["wa", "<waId>"]`, `["wa-name", "<name>"]`.
* Inbound: relay signed kind 9 reply in that thread, tags `h`, `e` (root), `["wa", "<waId>"]`,
  `["wa-dir", "in"]`, `["wamid", "<id>"]`, optional `["lead", "<leadId>"]`, and
  `["p", "<owning agent>"]` so the agent is woken. The UI shows the contact as the author
  (the `wa-name` tag), not the relay.
* Outbound: same shape with `["wa-dir", "out"]`, `["wa-sender", "<pubkey>"]` and `["wa-msg", "<message id>"]`.
  An agent draft also carries `["wa-draft", "<message id>"]` and appears here when it is drafted
  (before it is sent); read its live state and current text from the `thread` query.
* Notices (token expired, quality change, template paused, contact paused, unconfirmed
  send, batch decisions): relay signed kind 9 in the channel with a `["wa-notice", "<code>"]` tag.

## CLI

`colony whatsapp drafts | draft approve | draft reject` (owner/admin decide), `status | templates | template-title | batch create | batch list | batch show |
batch approve | batch reject | queue | queue remove | send | safety list | safety never-contact | safety undo-never-contact |
safety undo-opt-out | unknown-send list | unknown-send check | unknown-send mark-delivered |
unknown-send resend | contacts | inbox | thread | cap`. `templates` prints the title first
and the Meta name second; `template-title --template <title or Meta name> --title "..."` renames
(owner/admin) or, with `--propose`, suggests a title (agents). Help text and the colony skill carry the rules:
templates first, short human replies, never more than one message in a row without a reply,
stop words honored.
