# French WhatsApp templates

One file per English template on the Messages settings board (seven, the sign in code included). Each file is the body
of Meta's template-create call (`POST /{waba-id}/message_templates`): `name`, `language`, `category` and `components`,
nothing else. The French name is the English name with `_fr`, and the variable slots (`{{1}}`, `{{2}}`) are the English
template's, in the same order.

| English template | French file | Category | Slots |
| --- | --- | --- | --- |
| `first_offer` | `first_offer_fr.json` | MARKETING | owner, business |
| `ss_preview_ready` | `ss_preview_ready_fr.json` | UTILITY | owner, business, button token |
| `ss_new_message` | `ss_new_message_fr.json` | UTILITY | assistant, business, button token |
| `ss_posts_ready` | `ss_posts_ready_fr.json` | UTILITY | owner, business, button token |
| `ss_payment_failed` | `ss_payment_failed_fr.json` | UTILITY | owner, business, button token |
| `ss_receipt` | `ss_receipt_fr.json` | UTILITY | owner, business (document header) |
| `ss_signin_code` | `ss_signin_code_fr.json` | AUTHENTICATION | the code |

## Rules the files follow

- No em-dashes. Bodies under 1,024 characters, button labels under 26.
- The offer ends with the opt-out line ("Pour ne plus recevoir de messages, répondez Stop."). The stop words are the same
  five in every language (Stop, Unsubscribe, Remove me, Yeka, Emisa) and the offer's "Build it" is the same phrase:
  a reply is matched on these words, never translated.
- The sign in code is an authentication template: Meta writes its text ("{{1}} est votre code de vérification.") and only
  the button label is ours, so the file has no body text.
- A URL button ends in `/n/{{1}}`, the notice token, as the English buttons do. The host is the production client
  portal (`my.signalstory.co.za`); the canary's host (`my.canary.signalstory.co.za`) is swapped in by whoever submits
  to the canary account, the same as for the English templates.
- The receipt's document header has no sample in the file: the submitter adds `example.header_handle` from the same
  sample receipt the English template used.

## Not done here

Submitting these to Meta and their approval are outside the build (spec section 18). Until a French template shows
Approved in Settings, Messages, the server sends the English one and says so in the activity log
(`template.fell_back_to_english`, Task 29). Two things need a French speaker before submission: the wording of all
seven (these are drafts, written for review), and the three templates whose English text does not exist in the code
yet (`first_offer`, `ss_posts_ready`, `ss_payment_failed`): their French files are checked only intrinsically by the
tests, never against a real English template, so do not submit these three on the basis of the tests. When their
English text lands in the catalogue (`ss_notices::TEMPLATES`) the test fails until they join the catalogue comparison,
and the French then follows the real English.

The tests are `crates/buzz-relay/src/ss/p6/lang/templates_fr_tests.rs`
(`cargo nextest run -p buzz-relay -E 'test(/templates_fr/)'`).
