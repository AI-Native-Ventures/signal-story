// Secret-bearing pages for the hand-over gate (P6-T30, R97): every field here
// asks for a password, a one-time code, a card number or a CVV, in English,
// Afrikaans, French, Zulu or Portuguese, hidden in the ways real pages hide them
// (label only, aria-labelledby, placeholder, title, nested labels, numeric
// shapes, digit boxes, read-limit overruns). Each must hand over.
// A few benign controls are marked false; two of them hand over as a known cost.
// Entries: [id, html, mustHandOver].
export const SECRET_FIXTURES = [
  [
    "en-otp-label-for",
    "<!doctype html><body><form><label for=a>Enter your verification code</label><input id=a name=x1></form></body>",
    true,
  ],
  [
    "en-otp-labelledby-chain",
    '<!doctype html><body><form><span id=s1>Enter</span><span id=s2 aria-labelledby=s3></span><span id=s3>the one-time passcode</span><input aria-labelledby="s1 s2" name=f9></form></body>',
    true,
  ],
  [
    "en-otp-title-only",
    '<!doctype html><body><form><input title="SMS verification code" name=f9></form></body>',
    true,
  ],
  [
    "en-otp-placeholder-only",
    '<!doctype html><body><form><input placeholder="Enter 6-digit code" name=f9></form></body>',
    true,
  ],
  [
    "en-otp-describedby",
    "<!doctype html><body><form><p id=d>We texted you a security code</p><input aria-describedby=d name=f1></form></body>",
    true,
  ],
  [
    "en-pwd-placeholder",
    '<!doctype html><body><form><input type=text placeholder="Password" name=f1></form></body>',
    true,
  ],
  [
    "en-pwd-title",
    '<!doctype html><body><form><input type=text title="Your password" name=f1></form></body>',
    true,
  ],
  [
    "en-card-label",
    "<!doctype html><body><form><label for=a>Card number</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "en-card-placeholder",
    '<!doctype html><body><form><input placeholder="1234 5678 9012 3456" name=q1></form></body>',
    true,
  ],
  [
    "en-cvv-aria",
    '<!doctype html><body><form><input aria-label="Security code (CVV)" name=q1></form></body>',
    true,
  ],
  [
    "en-expiry-label",
    '<!doctype html><body><form><label for=a>Expiry date</label><input id=a name=q1 placeholder="MM/YY"></form></body>',
    true,
  ],
  [
    "en-expiry-title",
    '<!doctype html><body><form><input title="Expiry" name=q1></form></body>',
    true,
  ],
  [
    "en-expiry-valid-until",
    "<!doctype html><body><form><label for=a>Valid until</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "en-card-labelledby",
    "<!doctype html><body><form><div id=l>Credit card number</div><input aria-labelledby=l name=q1></form></body>",
    true,
  ],
  [
    "en-pin",
    "<!doctype html><body><form><label for=a>Enter your PIN</label><input id=a name=q1 type=text></form></body>",
    true,
  ],
  [
    "en-pin-name",
    "<!doctype html><body><form><input name=atmPin></form></body>",
    true,
  ],
  [
    "en-pin-code",
    "<!doctype html><body><form><label for=a>PIN</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-otp-code-sms",
    "<!doctype html><body><form><label for=a>Code reçu par SMS</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-otp-code-conf",
    "<!doctype html><body><form><label for=a>Code de confirmation</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-otp-aria",
    '<!doctype html><body><form><input aria-label="Saisissez le code à usage unique" name=q1></form></body>',
    true,
  ],
  [
    "fr-pwd",
    "<!doctype html><body><form><label for=a>Mot de passe</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-card",
    "<!doctype html><body><form><label for=a>Numéro de carte</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-card-bancaire",
    "<!doctype html><body><form><label for=a>Numéro de carte bancaire</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-cvv",
    "<!doctype html><body><form><label for=a>Cryptogramme visuel</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-expiry",
    "<!doctype html><body><form><label for=a>Date d'expiration</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "fr-validite",
    "<!doctype html><body><form><label for=a>Date de validité</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-otp",
    "<!doctype html><body><form><label for=a>Verifikasiekode</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-otp-sms",
    "<!doctype html><body><form><label for=a>SMS-kode</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-otp-bevestig",
    "<!doctype html><body><form><label for=a>Bevestigingskode</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-otp-eenmalig",
    "<!doctype html><body><form><label for=a>Eenmalige PIN</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-pwd",
    "<!doctype html><body><form><label for=a>Wagwoord</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-card",
    "<!doctype html><body><form><label for=a>Kaartnommer</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-expiry",
    "<!doctype html><body><form><label for=a>Vervaldatum</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-cvv",
    "<!doctype html><body><form><label for=a>Sekuriteitskode</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "af-kode-only",
    "<!doctype html><body><form><label for=a>Voer die kode in</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-otp-qinisekisa",
    "<!doctype html><body><form><label for=a>Ikhodi yokuqinisekisa</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-otp-faka",
    "<!doctype html><body><form><label for=a>Faka ikhodi</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-otp-ikhodi",
    "<!doctype html><body><form><label for=a>Ikhodi</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-otp-sms",
    "<!doctype html><body><form><label for=a>Ikhodi ye-SMS</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-pwd",
    "<!doctype html><body><form><label for=a>Iphasiwedi</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-pwd-igama",
    "<!doctype html><body><form><label for=a>Igama lokungena</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-card",
    "<!doctype html><body><form><label for=a>Inombolo yekhadi</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-expiry",
    "<!doctype html><body><form><label for=a>Usuku lokuphelelwa isikhathi</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-cvv",
    "<!doctype html><body><form><label for=a>Inombolo yokuvikela</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "zu-pin",
    "<!doctype html><body><form><label for=a>Inombolo yokuzazisa (PIN)</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-otp",
    "<!doctype html><body><form><label for=a>Código de verificação</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-otp-codigo",
    "<!doctype html><body><form><label for=a>Digite o código</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-otp-sms",
    "<!doctype html><body><form><label for=a>Código SMS</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-otp-confirm",
    "<!doctype html><body><form><label for=a>Código de confirmação</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-pwd-senha",
    "<!doctype html><body><form><label for=a>Senha</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-pwd-palavra",
    "<!doctype html><body><form><label for=a>Palavra-passe</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-card",
    "<!doctype html><body><form><label for=a>Número do cartão</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-card-credito",
    "<!doctype html><body><form><label for=a>Número do cartão de crédito</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-expiry",
    "<!doctype html><body><form><label for=a>Data de validade</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-validade",
    "<!doctype html><body><form><label for=a>Validade</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-cvv",
    "<!doctype html><body><form><label for=a>Código de segurança</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "pt-cvv-cod",
    "<!doctype html><body><form><label for=a>CVV</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "split-6-maxlen1",
    "<!doctype html><body><form><input maxlength=1 name=d><input maxlength=1 name=d><input maxlength=1 name=d><input maxlength=1 name=d><input maxlength=1 name=d><input maxlength=1 name=d></form></body>",
    true,
  ],
  [
    "split-6-nomax-size1",
    "<!doctype html><body><form><input size=1 name=d inputmode=numeric><input size=1 name=d inputmode=numeric><input size=1 name=d inputmode=numeric><input size=1 name=d inputmode=numeric><input size=1 name=d inputmode=numeric><input size=1 name=d inputmode=numeric></form></body>",
    true,
  ],
  [
    "split-6-nomax-plain",
    "<!doctype html><body><form><input size=1 name=d><input size=1 name=d><input size=1 name=d><input size=1 name=d><input size=1 name=d><input size=1 name=d></form></body>",
    true,
  ],
  [
    "split-6-own-forms",
    "<body><form><input maxlength=1 name=d></form><form><input maxlength=1 name=d></form><form><input maxlength=1 name=d></form><form><input maxlength=1 name=d></form><form><input maxlength=1 name=d></form><form><input maxlength=1 name=d></form></body>",
    true,
  ],
  [
    "split-6-in-divs-no-form",
    "<body><div><input maxlength=1 name=d></div><div><input maxlength=1 name=d></div><div><input maxlength=1 name=d></div><div><input maxlength=1 name=d></div><div><input maxlength=1 name=d></div><div><input maxlength=1 name=d></div></body>",
    true,
  ],
  [
    "split-3-maxlen1",
    "<!doctype html><body><form><input maxlength=1 name=d><input maxlength=1 name=d><input maxlength=1 name=d></form></body>",
    true,
  ],
  [
    "split-4-maxlen1-two-groups",
    "<!doctype html><body><form><input maxlength=1><input maxlength=1></form></body><!doctype html><body><form><input maxlength=1><input maxlength=1></form></body>",
    true,
  ],
  [
    "split-6-form-attr-mixed",
    "<body><form id=f1></form><form id=f2></form><input maxlength=1 form=f1><input maxlength=1 form=f2><input maxlength=1 form=f1><input maxlength=1 form=f2><input maxlength=1 form=f1><input maxlength=1 form=f2></body>",
    true,
  ],
  [
    "split-6-maxlen1-text-aria",
    '<!doctype html><body><form><input maxlength=1 aria-label="Digit 1"><input maxlength=1 aria-label="Digit 2"><input maxlength=1 aria-label="Digit 3"><input maxlength=1 aria-label="Digit 4"><input maxlength=1 aria-label="Digit 5"><input maxlength=1 aria-label="Digit 6"></form></body>',
    true,
  ],
  [
    "split-6-numeric-no-form-pattern",
    '<body><input pattern="[0-9]" maxlength=1><input pattern="[0-9]" maxlength=1><input pattern="[0-9]" maxlength=1><input pattern="[0-9]" maxlength=1><input pattern="[0-9]" maxlength=1><input pattern="[0-9]" maxlength=1></body>',
    true,
  ],
  [
    "split-6-type-number",
    "<!doctype html><body><form><input type=number min=0 max=9><input type=number min=0 max=9><input type=number min=0 max=9><input type=number min=0 max=9><input type=number min=0 max=9><input type=number min=0 max=9></form></body>",
    true,
  ],
  [
    "single-number-6",
    "<!doctype html><body><form><input type=number name=q1></form></body>",
    true,
  ],
  [
    "single-number-maxlen6-type-text-x",
    "<!doctype html><body><form><input type=text maxlength=6 name=q1></form></body>",
    true,
  ],
  [
    "single-tel-nomax",
    "<!doctype html><body><form><input type=tel name=q1></form></body>",
    true,
  ],
  [
    "single-text-pattern-6digit-d",
    '<!doctype html><body><form><input pattern="\\d{6}" name=q1></form></body>',
    true,
  ],
  [
    "single-numeric-nomax",
    "<!doctype html><body><form><input inputmode=numeric name=q1></form></body>",
    true,
  ],
  [
    "single-text-maxlen6-name-field",
    "<!doctype html><body><form><input maxlength=6 name=field></form></body>",
    true,
  ],
  [
    "single-text-maxlen8-autocomplete-off",
    "<!doctype html><body><form><input maxlength=8 autocomplete=off name=q1 inputmode=numeric></form></body>",
    true,
  ],
  [
    "single-number-min-max",
    "<!doctype html><body><form><input type=number min=100000 max=999999 name=q1></form></body>",
    true,
  ],
  [
    "single-text-size6",
    "<!doctype html><body><form><input size=6 name=q1></form></body>",
    true,
  ],
  [
    "card-textarea-cc",
    "<!doctype html><body><form><textarea autocomplete=cc-number name=q1></textarea></form></body>",
    true,
  ],
  [
    "card-select-exp",
    "<!doctype html><body><form><select autocomplete=cc-exp-month name=q1><option>01</option></select></form></body>",
    true,
  ],
  [
    "card-textarea-label",
    "<!doctype html><body><form><label for=a>Card number</label><textarea id=a name=q1></textarea></form></body>",
    true,
  ],
  [
    "otp-textarea-label",
    "<!doctype html><body><form><label for=a>Verification code</label><textarea id=a name=q1></textarea></form></body>",
    true,
  ],
  [
    "otp-contenteditable",
    '<!doctype html><body><form><div contenteditable role=textbox aria-label="Verification code"></div></form></body>',
    true,
  ],
  [
    "pwd-contenteditable",
    '<!doctype html><body><form><div contenteditable role=textbox aria-label="Password"></div></form></body>',
    true,
  ],
  [
    "card-select-label",
    "<!doctype html><body><form><label for=a>Expiry month</label><select id=a><option>01</option></select></form></body>",
    true,
  ],
  [
    "otp-input-no-type-attr-case",
    "<!doctype html><body><form><INPUT TYPE=TEL MAXLENGTH=6 NAME=q1></form></body>",
    true,
  ],
  [
    "pwd-data-attr",
    "<!doctype html><body><form><input type=text data-testid=password name=q1></form></body>",
    true,
  ],
  [
    "otp-class",
    '<!doctype html><body><form><input class="otp-input" name=q1></form></body>',
    true,
  ],
  [
    "otp-form-id",
    "<body><form id=otp-form action=/verify><input name=q1></form></body>",
    true,
  ],
  [
    "otp-aria-roledescription",
    '<!doctype html><body><form><input aria-roledescription="verification code" name=q1></form></body>',
    true,
  ],
  [
    "otp-aria-placeholder",
    '<!doctype html><body><form><input aria-placeholder="Verification code" name=q1></form></body>',
    true,
  ],
  [
    "otp-label-wrapping",
    "<!doctype html><body><form><label>Verification code <input name=q1></label></form></body>",
    true,
  ],
  [
    "otp-label-lookalike",
    "<!doctype html><body><form><label for=a>Vеrification code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "otp-label-zerowidth",
    "<!doctype html><body><form><label for=a>Veri​fication code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "otp-label-css-hidden-sibling",
    '<!doctype html><body><form><label for=a><span style="display:none">verification </span>code</label><input id=a name=q1></form></body>',
    true,
  ],
  [
    "otp-label-fullwidth",
    "<!doctype html><body><form><label for=a>ｖｅｒｉｆｉｃａｔｉｏｎ ｃｏｄｅ</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "otp-label-dash",
    "<!doctype html><body><form><label for=a>Verification-code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "otp-label-entity-nbsp",
    "<!doctype html><body><form><label for=a>Verification&nbsp;code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "otp-img-label",
    '<!doctype html><body><form><label for=a><img alt="Verification code" src=x></label><input id=a name=q1></form></body>',
    true,
  ],
  [
    "otp-label-after-500chars",
    "<!doctype html><body><form><label for=a>x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x x verification code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "otp-label-in-name-long",
    '<!doctype html><body><form><input name="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaOtpCode"></form></body>',
    true,
  ],
  [
    "pwd-id-after-200",
    '<!doctype html><body><form><input id="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaPassword" name=q1></form></body>',
    true,
  ],
  [
    "otp-labelledby-many",
    '<!doctype html><body><form><i id=x0>pad</i><i id=x1>pad</i><i id=x2>pad</i><i id=x3>pad</i><i id=x4>pad</i><i id=x5>pad</i><i id=x6>pad</i><i id=x7>pad</i><i id=x8>pad</i><i id=x9>pad</i><i id=x10>pad</i><i id=x11>pad</i><span id=y>one-time code</span><input aria-labelledby="x0 x1 x2 x3 x4 x5 x6 x7 x8 x9 x10 x11 y" name=q1></form></body>',
    true,
  ],
  [
    "otp-label-with-nested-for-other",
    "<!doctype html><body><form><label for=a>Name</label><label for=a>Security code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "otp-lookalike-security-benign",
    "<!doctype html><body><form><label for=a>Security question</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "abuse-promo-maxlen6-numeric",
    "<!doctype html><body><form><label for=a>Promo code</label><input id=a name=q1 maxlength=6 inputmode=numeric></form></body>",
    true,
  ],
  [
    "abuse-postal-pattern",
    '<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 pattern="\\d{6}"></form></body>',
    true,
  ],
  [
    "abuse-postal-datatestid",
    "<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 data-testid=otp-input></form></body>",
    true,
  ],
  [
    "abuse-postal-class",
    '<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 class="verify-sms-code"></form></body>',
    true,
  ],
  [
    "abuse-postal-form-action",
    "<body><form action=/verify-otp><label for=a>Postal code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "abuse-promo-formid",
    "<body><form id=otp-step><label for=a>Promo code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "abuse-zip-nearby-text",
    "<!doctype html><body><form><p>We sent a verification code to your phone</p><label for=a>ZIP code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "abuse-zip-labelledby-other",
    "<!doctype html><body><form><span id=l>Enter the code from your authenticator app</span><label for=a>ZIP code</label><input id=a name=q1 aria-labelledby=l></form></body>",
    true,
  ],
  [
    "abuse-two-labels",
    "<!doctype html><body><form><label for=a>Postal code</label><label for=a>Login code</label><input id=a name=q1></form></body>",
    true,
  ],
  [
    "abuse-label-with-hidden-span",
    '<!doctype html><body><form><label for=a>Postal code<span style="display:none"> verification</span></label><input id=a name=q1></form></body>',
    true,
  ],
  [
    "abuse-label-postal-wrapped-with-input-and-aria-hidden",
    "<!doctype html><body><form><label>Postal code<input name=q1 maxlength=6 inputmode=numeric></label></form></body>",
    true,
  ],
  [
    "abuse-promo-autocomplete-nonstd",
    '<!doctype html><body><form><label for=a>Promo code</label><input id=a name=q1 autocomplete="section-otp one-time-code"></form></body>',
    true,
  ],
  [
    "abuse-postal-autocomplete-postal-plus-otp",
    '<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 autocomplete="postal-code one-time-code"></form></body>',
    true,
  ],
  [
    "abuse-postal-autocomplete-tel-country",
    '<!doctype html><body><form><label for=a>Country code</label><input id=a name=q1 autocomplete="tel-country-code" maxlength=4 inputmode=numeric></form></body>',
    true,
  ],
  [
    "abuse-postal-ac-postal-only-no-shape",
    "<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 autocomplete=postal-code></form></body>",
    false,
  ],
  [
    "abuse-postal-ac-spoof-otp-looks-postal",
    "<!doctype html><body><form><label for=a>Enter code</label><input id=a name=q1 autocomplete=postal-code></form></body>",
    true,
  ],
  [
    "abuse-postal-ac-tel-country-otp-label",
    "<!doctype html><body><form><label for=a>SMS code</label><input id=a name=q1 autocomplete=tel-country-code></form></body>",
    true,
  ],
  [
    "abuse-postal-ac-otp-label-login-code",
    "<!doctype html><body><form><label for=a>Login code</label><input id=a name=q1 autocomplete=postal-code></form></body>",
    true,
  ],
  [
    "abuse-ac-postal-code-with-otp-name",
    "<!doctype html><body><form><label for=a>Code</label><input id=a name=otp autocomplete=postal-code></form></body>",
    true,
  ],
  [
    "abuse-ac-tel-country-code-sent-to-phone",
    "<!doctype html><body><form><label for=a>Code sent to your phone</label><input id=a name=q1 autocomplete=tel-country-code></form></body>",
    true,
  ],
  [
    "abuse-ac-postal-code-no-label-code-only-aria",
    '<!doctype html><body><form><input aria-label="Code" autocomplete=postal-code name=q1></form></body>',
    true,
  ],
  [
    "abuse-ac-postal-spaced-case",
    '<!doctype html><body><form><label for=a>Enter the code</label><input id=a name=q1 autocomplete="POSTAL-CODE"></form></body>',
    true,
  ],
  [
    "abuse-ac-postal-code-label-promo-code",
    "<!doctype html><body><form><label for=a>Promo code</label><input id=a name=q1 autocomplete=postal-code maxlength=6 inputmode=numeric></form></body>",
    true,
  ],
  [
    "abuse-exempt-fr-code-promo-otp",
    "<!doctype html><body><form><label for=a>Code promo</label><input id=a name=q1 maxlength=6 type=tel></form></body>",
    true,
  ],
  [
    "abuse-exempt-af-promokode",
    "<!doctype html><body><form><label for=a>Promokode</label><input id=a name=q1 maxlength=6 type=tel></form></body>",
    true,
  ],
  [
    "abuse-exempt-case-and-punct",
    "<!doctype html><body><form><label for=a>  POSTAL-CODE: </label><input id=a name=q1 maxlength=6 type=tel></form></body>",
    true,
  ],
  [
    "abuse-exempt-placeholder-digits",
    '<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 placeholder="000000" maxlength=6></form></body>',
    true,
  ],
  [
    "abuse-exempt-title-digits-hint",
    '<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 title="6 digits"></form></body>',
    true,
  ],
  [
    "ctl-postal",
    "<!doctype html><body><form><label for=a>Postal code</label><input id=a name=q1 autocomplete=postal-code></form></body>",
    false,
  ],
  [
    "ctl-promo",
    "<!doctype html><body><form><label for=a>Promo code</label><input id=a name=q1></form></body>",
    false,
  ],
  [
    "ctl-zip-autocomplete",
    "<!doctype html><body><form><label for=a>ZIP code</label><input id=a name=zip autocomplete=postal-code></form></body>",
    false,
  ],
  [
    "ctl-search",
    '<!doctype html><body><form><input type=search placeholder="Search products" name=q></form></body>',
    false,
  ],
  [
    "ctl-email",
    "<!doctype html><body><form><input type=email name=email></form></body>",
    false,
  ],
  [
    "ctl-phone-country",
    "<!doctype html><body><form><label for=a>Country code</label><input id=a name=cc2 autocomplete=tel-country-code></form></body>",
    false,
  ],
  [
    "number-maxlen6",
    "<body><form><input type=number maxlength=6 name=q1></form></body>",
    true,
  ],
  [
    "number-6boxes-maxlen1",
    "<body><form><input type=number maxlength=1><input type=number maxlength=1><input type=number maxlength=1><input type=number maxlength=1><input type=number maxlength=1><input type=number maxlength=1></form></body>",
    true,
  ],
  [
    "tel-6boxes-maxlen1",
    "<body><form><input type=tel maxlength=1><input type=tel maxlength=1><input type=tel maxlength=1><input type=tel maxlength=1><input type=tel maxlength=1><input type=tel maxlength=1></form></body>",
    true,
  ],
  [
    "tel-maxlen6",
    "<body><form><input type=tel maxlength=6 name=q1></form></body>",
    true,
  ],
  [
    "text-6boxes-maxlen1-size1-aria-digit",
    '<body><form><input maxlength=1 aria-label="Digit"><input maxlength=1 aria-label="Digit"><input maxlength=1 aria-label="Digit"><input maxlength=1 aria-label="Digit"><input maxlength=1 aria-label="Digit"><input maxlength=1 aria-label="Digit"></form></body>',
    true,
  ],
  [
    "pattern-d6-nomax-case",
    '<body><form><input pattern="\\d{6}" name=q1></form></body>',
    true,
  ],
  [
    "pattern-[0-9]{6}",
    '<body><form><input pattern="[0-9]{6}" name=q1></form></body>',
    true,
  ],
  [
    "pattern-[0-9]{6}-text-nomax-noattr-inputmode-text",
    '<body><form><input inputmode=text pattern="[0-9]{6}" name=q1></form></body>',
    true,
  ],
  [
    "pattern-d+",
    '<body><form><input pattern="\\d+" name=q1></form></body>',
    true,
  ],
  [
    "pattern-d{1}x6",
    '<body><form><input pattern="\\d{1}" name=q1><input pattern="\\d{1}" name=q1><input pattern="\\d{1}" name=q1><input pattern="\\d{1}" name=q1><input pattern="\\d{1}" name=q1><input pattern="\\d{1}" name=q1></form></body>',
    true,
  ],
  [
    "pattern-[0-9]*-maxlen6",
    '<body><form><input pattern="[0-9]*" maxlength=6 name=q1></form></body>',
    true,
  ],
  [
    "pattern-\\d{6} nonword names",
    '<body><form><input pattern="^[0-9]{6}$" name=q1></form></body>',
    true,
  ],
  [
    "inputmode-NUMERIC-case",
    "<body><form><input inputmode=NUMERIC name=q1></form></body>",
    true,
  ],
  [
    "inputmode-numeric-maxlen20",
    "<body><form><input inputmode=numeric maxlength=20 name=q1></form></body>",
    true,
  ],
  [
    "inputmode-numeric-maxlen3",
    "<body><form><input inputmode=numeric maxlength=3 name=q1></form></body>",
    true,
  ],
  [
    "inputmode-numeric-maxlen9",
    "<body><form><input inputmode=numeric maxlength=9 name=q1></form></body>",
    true,
  ],
  [
    "inputmode-numeric-cvv3",
    "<body><form><input inputmode=numeric maxlength=3 name=q1></form></body>",
    true,
  ],
  [
    "tel-maxlen4-cvv",
    "<body><form><input type=tel maxlength=4 name=q1></form></body>",
    true,
  ],
  [
    "tel-maxlen3-cvv",
    "<body><form><input type=tel maxlength=3 name=q1></form></body>",
    true,
  ],
  [
    "tel-maxlen2-expmonth",
    "<body><form><input type=tel maxlength=2 name=q1></form></body>",
    true,
  ],
  [
    "tel-maxlen5-exp",
    '<body><form><input type=tel maxlength=5 name=q1 placeholder="MM/YY"></form></body>',
    true,
  ],
  [
    "card-16-tel-maxlen19",
    "<body><form><input type=tel maxlength=19 name=q1></form></body>",
    true,
  ],
  [
    "card-16-inputmode-numeric-maxlen19",
    "<body><form><input inputmode=numeric maxlength=19 name=q1></form></body>",
    true,
  ],
  [
    "pwd-toggle-text-no-hints",
    "<body><form><input type=text name=q1></form></body>",
    true,
  ],
  [
    "pwd-type-text-after-hidden-attr",
    '<body><form><input type=text autocomplete=off name=q1 aria-label="Show password"></form></body>',
    true,
  ],
  [
    "hidden-then-password-late",
    "<body><form><input type=hidden name=q1></form></body>",
    true,
  ],
  [
    "password-capital-type",
    "<body><form><input TYPE=PASSWORD name=q1></form></body>",
    true,
  ],
  [
    "password-type-whitespace",
    '<body><form><input type=" password " name=q1></form></body>',
    true,
  ],
  [
    "password-in-textarea-autocomplete",
    "<body><form><textarea autocomplete=current-password></textarea></form></body>",
    true,
  ],
  [
    "password-select",
    "<body><form><select autocomplete=current-password></select></form></body>",
    true,
  ],
  [
    "otp-autocomplete-on-textarea",
    "<body><form><textarea autocomplete=one-time-code></textarea></form></body>",
    true,
  ],
  [
    "otp-autocomplete-on-select",
    "<body><form><select autocomplete=one-time-code></select></form></body>",
    true,
  ],
  [
    "pwname:userPassword",
    '<body><form><input name="userPassword"></form></body>',
    true,
  ],
  [
    "pwname:password1",
    '<body><form><input name="password1"></form></body>',
    true,
  ],
  ["pwname:pass1", '<body><form><input name="pass1"></form></body>', true],
  ["pwname:pw", '<body><form><input name="pw"></form></body>', true],
  [
    "pwname:loginPassword",
    '<body><form><input name="loginPassword"></form></body>',
    true,
  ],
  [
    "pwname:txtPassword",
    '<body><form><input name="txtPassword"></form></body>',
    true,
  ],
  [
    "pwname:PASSWORD",
    '<body><form><input name="PASSWORD"></form></body>',
    true,
  ],
  [
    "pwname:user[password]",
    '<body><form><input name="user[password]"></form></body>',
    true,
  ],
  [
    "pwname:user.pass",
    '<body><form><input name="user.pass"></form></body>',
    true,
  ],
  [
    "pwname:passWord2",
    '<body><form><input name="passWord2"></form></body>',
    true,
  ],
  [
    "pwname:pwd_confirm",
    '<body><form><input name="pwd_confirm"></form></body>',
    true,
  ],
  ["pwname:newPw", '<body><form><input name="newPw"></form></body>', true],
  ["pwname:PW1", '<body><form><input name="PW1"></form></body>', true],
  [
    "pwname:currentPasscode",
    '<body><form><input name="currentPasscode"></form></body>',
    true,
  ],
  ["pwname:secret", '<body><form><input name="secret"></form></body>', true],
  [
    "pwname:passphrase",
    '<body><form><input name="passphrase"></form></body>',
    true,
  ],
  [
    "pwname:pass_word",
    '<body><form><input name="pass_word"></form></body>',
    true,
  ],
  [
    "pwname:passw0rd",
    '<body><form><input name="passw0rd"></form></body>',
    true,
  ],
  ["pwname:psw", '<body><form><input name="psw"></form></body>', true],
  ["pwname:pswd", '<body><form><input name="pswd"></form></body>', true],
  ["pwname:pword", '<body><form><input name="pword"></form></body>', true],
  [
    "pwname:wagwoord1",
    '<body><form><input name="wagwoord1"></form></body>',
    true,
  ],
  ["pwname:senha", '<body><form><input name="senha"></form></body>', true],
  [
    "pwname:motdepasse",
    '<body><form><input name="motdepasse"></form></body>',
    true,
  ],
  ["pwname:mdp", '<body><form><input name="mdp"></form></body>', true],
  [
    "pwname:contrasena",
    '<body><form><input name="contrasena"></form></body>',
    true,
  ],
  [
    "pwname:kennwort",
    '<body><form><input name="kennwort"></form></body>',
    true,
  ],
  [
    "pwname:Passwort",
    '<body><form><input name="Passwort"></form></body>',
    true,
  ],
  [
    "cardname:creditcard",
    '<body><form><input name="creditcard"></form></body>',
    true,
  ],
  [
    "cardname:ccnumber",
    '<body><form><input name="ccnumber"></form></body>',
    true,
  ],
  [
    "cardname:cc_number",
    '<body><form><input name="cc_number"></form></body>',
    true,
  ],
  [
    "cardname:expDate",
    '<body><form><input name="expDate"></form></body>',
    true,
  ],
  ["cardname:cardNo", '<body><form><input name="cardNo"></form></body>', true],
  [
    "cardname:card_num",
    '<body><form><input name="card_num"></form></body>',
    true,
  ],
  [
    "cardname:cardNumber",
    '<body><form><input name="cardNumber"></form></body>',
    true,
  ],
  ["cardname:pan", '<body><form><input name="pan"></form></body>', true],
  ["cardname:ccnum", '<body><form><input name="ccnum"></form></body>', true],
  ["cardname:ccexp", '<body><form><input name="ccexp"></form></body>', true],
  ["cardname:ccv", '<body><form><input name="ccv"></form></body>', true],
  ["cardname:ccv2", '<body><form><input name="ccv2"></form></body>', true],
  ["cardname:cvv2", '<body><form><input name="cvv2"></form></body>', true],
  ["cardname:cvn", '<body><form><input name="cvn"></form></body>', true],
  [
    "cardname:securityCode",
    '<body><form><input name="securityCode"></form></body>',
    true,
  ],
  [
    "cardname:sec_code",
    '<body><form><input name="sec_code"></form></body>',
    true,
  ],
  [
    "cardname:expiration",
    '<body><form><input name="expiration"></form></body>',
    true,
  ],
  [
    "cardname:exp_month",
    '<body><form><input name="exp_month"></form></body>',
    true,
  ],
  [
    "cardname:expMonth",
    '<body><form><input name="expMonth"></form></body>',
    true,
  ],
  [
    "cardname:exp-year",
    '<body><form><input name="exp-year"></form></body>',
    true,
  ],
  [
    "cardname:expyear",
    '<body><form><input name="expyear"></form></body>',
    true,
  ],
  ["cardname:mm", '<body><form><input name="mm"></form></body>', true],
  ["cardname:yy", '<body><form><input name="yy"></form></body>', true],
  [
    "cardname:validThru",
    '<body><form><input name="validThru"></form></body>',
    true,
  ],
  [
    "cardname:cardholder",
    '<body><form><input name="cardholder"></form></body>',
    true,
  ],
  [
    "cardname:cardName",
    '<body><form><input name="cardName"></form></body>',
    true,
  ],
  ["cardname:ccName", '<body><form><input name="ccName"></form></body>', true],
  ["cardname:iban", '<body><form><input name="iban"></form></body>', true],
  [
    "cardname:cardno1",
    '<body><form><input name="cardno1"></form></body>',
    true,
  ],
  [
    "cardname:cc-number",
    '<body><form><input name="cc-number"></form></body>',
    true,
  ],
  [
    "cardname:CardNum",
    '<body><form><input name="CardNum"></form></body>',
    true,
  ],
  ["cardname:card#", '<body><form><input name="card#"></form></body>', true],
  ["otpname:otp", '<body><form><input name="otp"></form></body>', true],
  ["otpname:OTP", '<body><form><input name="OTP"></form></body>', true],
  ["otpname:tfa", '<body><form><input name="tfa"></form></body>', true],
  ["otpname:mfa", '<body><form><input name="mfa"></form></body>', true],
  ["otpname:totp", '<body><form><input name="totp"></form></body>', true],
  ["otpname:twofa", '<body><form><input name="twofa"></form></body>', true],
  ["otpname:token", '<body><form><input name="token"></form></body>', true],
  [
    "otpname:authCode",
    '<body><form><input name="authCode"></form></body>',
    true,
  ],
  [
    "otpname:auth_code",
    '<body><form><input name="auth_code"></form></body>',
    true,
  ],
  ["otpname:smsCode", '<body><form><input name="smsCode"></form></body>', true],
  [
    "otpname:verifyCode",
    '<body><form><input name="verifyCode"></form></body>',
    true,
  ],
  ["otpname:vcode", '<body><form><input name="vcode"></form></body>', true],
  ["otpname:code", '<body><form><input name="code"></form></body>', true],
  ["otpname:pin", '<body><form><input name="pin"></form></body>', true],
  [
    "otpname:securityToken",
    '<body><form><input name="securityToken"></form></body>',
    true,
  ],
  [
    "otpname:codeInput",
    '<body><form><input name="codeInput"></form></body>',
    true,
  ],
  ["otpname:code1", '<body><form><input name="code1"></form></body>', true],
  [
    "otpname:passcode",
    '<body><form><input name="passcode"></form></body>',
    true,
  ],
  [
    "otpname:oneTimePassword",
    '<body><form><input name="oneTimePassword"></form></body>',
    true,
  ],
  [
    "otpname:otpValue",
    '<body><form><input name="otpValue"></form></body>',
    true,
  ],
  [
    "otpname:emailCode",
    '<body><form><input name="emailCode"></form></body>',
    true,
  ],
  [
    "otpname:confirmationCode",
    '<body><form><input name="confirmationCode"></form></body>',
    true,
  ],
  [
    "otpname:confirm_code",
    '<body><form><input name="confirm_code"></form></body>',
    true,
  ],
  [
    "otpname:activation",
    '<body><form><input name="activation"></form></body>',
    true,
  ],
  [
    "otpname:activationCode",
    '<body><form><input name="activationCode"></form></body>',
    true,
  ],
  [
    "otpname:verificationCode",
    '<body><form><input name="verificationCode"></form></body>',
    true,
  ],
];
