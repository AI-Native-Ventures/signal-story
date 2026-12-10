import { CONFUSABLES, isCredentialField } from "./classifier.mjs";

/**
 * Field gate for hand-over (P6-T30, ruling R97). The agent may type only into
 * a field that this module can POSITIVELY classify as safe. Every other field
 * hands over: unknown labels, numeric shapes, fields it cannot fully read.
 * Word lists for passwords, codes and cards are an extra veto on top of that,
 * never the gate: a field with a secret signal anywhere is not safe even when
 * it looks safe, and a field with no signal is still not safe until a safe
 * class says so.
 *
 * Safe classes (all must also carry no secret signal and no numeric shape):
 *   search      an input of type search
 *   autocomplete  a known non-secret autocomplete token
 *   label       an input, textarea, select or editable element whose visible
 *               label (own label, aria-labelledby, aria-label) exactly matches
 *               a short harmless phrase
 *
 * Enumeration fails closed (R98): beside inputs, textareas and selects, every
 * contenteditable element, every role textbox/searchbox/combobox/spinbutton,
 * every tabindex widget that is not plainly a button or a link, every open
 * shadow root, and every same-origin frame is walked. A defined custom element
 * whose shadow root cannot be seen (closed), a frame that cannot be read, a
 * page in designMode, or any text cut by a read limit hands over.
 *
 * WIRING REQUIREMENT (accepted residual, R98): this module judges what a page
 * says about its own fields. A page whose safe signal contradicts its real
 * purpose (autocomplete=email on a one-time code box, a harmless label over a
 * card field, a code request written in the grandparent) can pass. That is
 * accepted: honest sites label fields truthfully, and a lying page gains
 * nothing, because the agent never holds the person's passwords, codes or card
 * numbers. The wiring MUST keep it so: no secret value (password, code, card
 * number) may be handed to the agent, stored where the agent can read it, or
 * typed on the agent's behalf. The check must also run before every agent
 * action, not once per navigation, and cross-origin frames and closed shadow
 * roots must be covered by the host (for example CDP DOM.getDocument with
 * pierce) because they cannot be read from here.
 *
 * Pure functions over DOM elements; no timers, no state except a WeakSet of
 * elements that were ever passwords.
 */

const MAX_ATTR = 500;
const MAX_ATTRS = 64;
const MAX_ID_REFS = 10;
const MAX_LABELS = 8;
const MAX_LABEL_TEXT = 500;
const MAX_NEARBY_TEXT = 20000;
const MAX_NAMED_DESCENDANTS = 50;
const MAX_ELEMENTS = 100000;
const MAX_FIELDS = 2000;
const MAX_SHADOW_DEPTH = 8;

/** A source is longer than the read limit: not read, so not safe. */
class ReadLimit extends Error {}

/** Fields that have ever been type=password, for the life of the page. */
const everPassword = new WeakSet();

export const PASSWORD_SELECTOR =
  'input[type="password" i], input[autocomplete~="current-password" i], input[autocomplete~="new-password" i]';

/** Remember a password field: it stays secret if a toggle turns it into text. */
export function rememberPassword(element) {
  everPassword.add(element);
}

// ---- folding and words ----------------------------------------------------

const ZERO = "(?<![\\p{L}\\p{N}])";
const END = "(?![\\p{L}\\p{N}])";

const MORE_LOOKALIKES = Object.entries({
  // Cyrillic and Greek letters that read as Latin ones.
  г: "r",
  ґ: "r",
  п: "n",
  ш: "w",
  ь: "b",
  ӏ: "l",
  ǀ: "l",
  ԛ: "q",
  ԝ: "w",
  ɡ: "g",
  ε: "e",
  η: "n",
  μ: "u",
  π: "n",
  β: "b",
  γ: "y",
  ω: "w",
  υ: "u",
  χ: "x",
  ϲ: "c",
  ς: "s",
  σ: "o",
  // Latin look-alikes and small capitals.
  ı: "i",
  ſ: "s",
  ᴀ: "a",
  ʙ: "b",
  ᴄ: "c",
  ᴅ: "d",
  ᴇ: "e",
  ꜰ: "f",
  ɢ: "g",
  ʜ: "h",
  ɪ: "i",
  ᴊ: "j",
  ᴋ: "k",
  ʟ: "l",
  ᴍ: "m",
  ɴ: "n",
  ᴏ: "o",
  ᴘ: "p",
  ǫ: "q",
  ʀ: "r",
  ꜱ: "s",
  ᴛ: "t",
  ᴜ: "u",
  ᴠ: "v",
  ᴡ: "w",
  ʏ: "y",
  ᴢ: "z",
});
const LOOKALIKES = new Map([...CONFUSABLES, ...MORE_LOOKALIKES]);

// Characters that draw nothing: zero-width, joiners, soft hyphen, the braille
// blank and the Hangul fillers. They are dropped before any matching, so they
// cannot split a word.
const INVISIBLE =
  /[\p{Default_Ignorable_Code_Point}\p{Cf}\u2800\u3164\u115f\u1160\uffa0\u17b4\u17b5\u180e]/gu;

/** The text with every invisible character removed. */
function strip(text) {
  return text.replace(INVISIBLE, "");
}

/**
 * Invisible characters dropped, accents removed, width and look-alike letters
 * folded to plain Latin (NFKC, Cyrillic, Greek, small capitals), lower case.
 * Used for every comparison.
 */
export function fold(text) {
  const base = strip(text)
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .normalize("NFKC")
    .toLowerCase();
  let out = "";
  for (const ch of base) out += LOOKALIKES.get(ch) ?? ch;
  return strip(out);
}

/** Letters and digits only, one space between words. */
function words(text) {
  return fold(text)
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

/** Words of an attribute: camelCase, digits and separators all split. */
function attributeWords(text) {
  return words(
    strip(text)
      .replace(/([\p{Ll}\p{N}])(\p{Lu})/gu, "$1 $2")
      .replace(/(\p{Lu}+)(\p{Lu}\p{Ll})/gu, "$1 $2")
      .replace(/(\p{L})(\p{N})/gu, "$1 $2")
      .replace(/(\p{N})(\p{L})/gu, "$1 $2"),
  );
}

const LEET = new Map(
  Object.entries({
    0: "o",
    1: "i",
    3: "e",
    4: "a",
    5: "s",
    7: "t",
    "@": "a",
    $: "s",
    "!": "i",
    "+": "t",
  }),
);

/** "p4ssw0rd" read the way a person reads it: "password". */
function leet(text) {
  let out = "";
  for (const ch of text) out += LEET.get(ch) ?? ch;
  return out;
}

/** "p a s s w o r d" (single letters in a run of three or more) joined up. */
function joinSingles(text) {
  const tokens = text.split(" ");
  const out = [];
  let run = [];
  const flush = () => {
    if (run.length >= 3) out.push(run.join(""));
    else out.push(...run);
    run = [];
  };
  for (const token of tokens) {
    if (/^\p{L}$/u.test(token)) run.push(token);
    else {
      flush();
      out.push(token);
    }
  }
  flush();
  return out.join(" ");
}

/**
 * The text a list of raw strings says, for the secret scan: the plain words,
 * the words with spaced-out letters joined, and the same read as leet.
 */
function signalText(raws) {
  const plain = [];
  const leeted = [];
  for (const raw of raws) {
    const a = attributeWords(raw);
    plain.push(a, joinSingles(a));
    const leetRaw = leet(strip(raw));
    for (const b of [attributeWords(leetRaw), words(leetRaw)])
      leeted.push(b, joinSingles(b));
  }
  return { plain: plain.join(" "), leet: leeted.join(" ") };
}

const wordRegex = (list) =>
  new RegExp(`${ZERO}(?:${list.join("|")})${END}`, "u");

// Secret signals. English, Afrikaans, French, Zulu, Portuguese, Spanish, German.
const PASSWORD_ALL = wordRegex([
  "pass",
  "passwords?",
  "passwort",
  "passwd",
  "passwrd",
  "pwd",
  "pw",
  "psw",
  "pswd",
  "pword",
  "passw0rd",
  "passphrase",
  "passcode",
  "passkey",
  "wagwoord",
  "wachtwoord",
  "kennwort",
  "mot de passe",
  "motdepasse",
  "mdp",
  "contrasena",
  "contrasenya",
  "senha",
  "palavra passe",
  "palavrapasse",
  "iphasiwedi",
  "secret",
  "secretkey",
  "clave",
  "chave",
  "geheimzahl",
  "geheimnis",
  "mot secret",
]);
const OTP_ALL = wordRegex([
  "otp",
  "totp",
  "hotp",
  "tfa",
  "mfa",
  "2fa",
  "twofa",
  "two factor",
  "one time",
  "onetime",
  "usage unique",
  "eenmalig\\p{L}*",
  "einmal\\p{L}*",
  "authenticat\\p{L}*",
  "auth",
  "authcode",
  "verif\\p{L}*",
  "sms",
  "secur\\p{L}*",
  "sekuriteit\\p{L}*",
  "segur\\p{L}*",
  "vikela",
  "digits?",
  "chiffres?",
  "syfers?",
  "digitos?",
  "activation",
  "pin",
  "pincode",
  "token",
  "\\p{L}*(?:code|kode|codigo|codice|khodi)",
]);
const CARD_ALL = wordRegex([
  "card",
  "carte",
  "cartao",
  "cartoes",
  "tarjeta",
  "credit",
  "debit",
  "credito",
  "debito",
  "cvv2?",
  "cvc2?",
  "csc",
  "cvn",
  "ccv2?",
  "cc",
  "ccnum",
  "ccnumber",
  "ccexp",
  "ccname",
  "cardnumber",
  "creditcard",
  "cardno",
  "cryptogramme",
  "expir\\p{L}*",
  "exp",
  "expdate",
  "expmonth",
  "expyear",
  "validade",
  "validit\\p{L}*",
  "valid until",
  "valid thru",
  "validthru",
  "validuntil",
  "vervaldatum",
  "phelelwa",
  "mmyy",
  "mm yy",
  "mm",
  "yy",
  "iban",
  "swift",
  "routing number",
  "account number",
  "sort code",
  "pan",
  "acct",
  "cardholder",
  "kaart\\p{L}*",
  "\\p{L}*kaart",
  "karte\\p{L}*",
  "\\p{L}*karte",
  "\\p{L}*khadi",
  "khadi\\p{L}*",
]);
// The same three, but only the unmistakable words: used on the surroundings of
// a field (its parent and its form), where ordinary words like "card" are layout.
const PASSWORD_STRONG = wordRegex([
  "passwords?",
  "passwort",
  "passwd",
  "pwd",
  "passcode",
  "wagwoord",
  "wachtwoord",
  "kennwort",
  "mot de passe",
  "motdepasse",
  "contrasena",
  "senha",
  "iphasiwedi",
]);
const OTP_STRONG = wordRegex([
  "otp",
  "totp",
  "hotp",
  "tfa",
  "mfa",
  "2fa",
  "twofa",
  "two factor",
  "one time",
  "onetime",
  "usage unique",
  "eenmalig\\p{L}*",
  "einmal\\p{L}*",
  "authenticat\\p{L}*",
  "verif\\p{L}*",
  "sms",
  "sekuriteit\\p{L}*",
]);
const CARD_STRONG = wordRegex([
  "cvv2?",
  "cvc2?",
  "csc",
  "cvn",
  "ccv2?",
  "ccnum",
  "ccnumber",
  "ccexp",
  "cardnumber",
  "creditcard",
  "cardno",
  "card number",
  "credit card",
  "cardholder",
  "cryptogramme",
  "iban",
]);

// Codes that are plainly not secrets. Removed before the secret scan, so a
// field named postal_code is not a code field. The phrase must be a whole
// phrase: "Login code (zip)" is still a code.
const HARMLESS_CODES = new RegExp(
  `${ZERO}(?:${[
    "postal code",
    "post code",
    "postcode",
    "postalcode",
    "zip code",
    "zipcode",
    "area code",
    "country code",
    "dial code",
    "promo code",
    "coupon code",
    "discount code",
    "voucher code",
    "code postal",
    "code promo",
    "code de reduction",
    "codigo postal",
    "codigo promocional",
    "poskode",
    "postkode",
    "areakode",
    "landkode",
    "promosiekode",
    "promokode",
    "koeponkode",
    "kortingskode",
    "afslagkode",
    "ikhodi yeposi",
  ].join("|")})${END}`,
  "gu",
);

function kindOfText(text, strongOnly) {
  const t = text.replace(HARMLESS_CODES, " ");
  if ((strongOnly ? PASSWORD_STRONG : PASSWORD_ALL).test(t))
    return "password_input";
  if ((strongOnly ? CARD_STRONG : CARD_ALL).test(t)) return "card_form";
  if ((strongOnly ? OTP_STRONG : OTP_ALL).test(t)) return "otp_input";
  return null;
}

/**
 * The kind of secret that raw strings carry, or null. The leet reading only
 * matches the unmistakable words, so "4" and "1" in ordinary names do not
 * turn into card words.
 */
function secretKind(raws, strongOnly) {
  const { plain, leet: leeted } = signalText(raws);
  return kindOfText(plain, strongOnly) ?? kindOfText(leeted, true);
}

// ---- safe classes ----------------------------------------------------------

/** Visible labels that are plainly harmless. Compared whole, never as a part. */
const PHRASES = new Set(
  [
    // English
    "name",
    "full name",
    "first name",
    "last name",
    "surname",
    "given name",
    "family name",
    "middle name",
    "your name",
    "email",
    "email address",
    "e-mail",
    "e-mail address",
    "your email",
    "address",
    "street address",
    "address line 1",
    "address line 2",
    "address line 3",
    "address 1",
    "address 2",
    "city",
    "town",
    "suburb",
    "province",
    "state",
    "region",
    "county",
    "country",
    "company",
    "company name",
    "business name",
    "organisation",
    "organization",
    "job title",
    "title",
    "website",
    "web site",
    "url",
    "subject",
    "message",
    "your message",
    "comments",
    "comment",
    "notes",
    "note",
    "description",
    "search",
    "search products",
    "query",
    "phone",
    "phone number",
    "telephone",
    "mobile",
    "mobile number",
    "cell number",
    "cellphone",
    "postal code",
    "zip code",
    "post code",
    "postcode",
    "zip",
    "area code",
    "country code",
    "dial code",
    "promo code",
    "coupon code",
    "discount code",
    "voucher code",
    "date of birth",
    "birthday",
    "post",
    "post title",
    "post text",
    "caption",
    "reply",
    "write a reply",
    "write a post",
    "what's on your mind",
    "response",
    // Afrikaans
    "naam",
    "volle naam",
    "voornaam",
    "van",
    "achternaam",
    "epos",
    "e-pos",
    "e-posadres",
    "adres",
    "straatadres",
    "stad",
    "dorp",
    "voorstad",
    "provinsie",
    "land",
    "maatskappy",
    "besigheidsnaam",
    "webwerf",
    "onderwerp",
    "boodskap",
    "kommentaar",
    "opmerkings",
    "soek",
    "telefoon",
    "telefoonnommer",
    "selfoon",
    "selfoonnommer",
    "poskode",
    "areakode",
    "landkode",
    "promosiekode",
    "promokode",
    "koeponkode",
    "kortingskode",
    "geboortedatum",
    "titel",
    "antwoord",
    // French
    "nom",
    "nom complet",
    "prénom",
    "nom de famille",
    "courriel",
    "adresse e-mail",
    "adresse email",
    "adresse",
    "ville",
    "région",
    "pays",
    "société",
    "entreprise",
    "site web",
    "objet",
    "sujet",
    "commentaire",
    "commentaires",
    "recherche",
    "rechercher",
    "téléphone",
    "numéro de téléphone",
    "code postal",
    "code promo",
    "code de réduction",
    "date de naissance",
    "titre",
    "réponse",
    // Zulu
    "igama",
    "igama eligcwele",
    "igama lokuqala",
    "isibongo",
    "imeyili",
    "i-imeyili",
    "ikheli",
    "ikheli le-imeyili",
    "idolobha",
    "isifunda",
    "isifundazwe",
    "izwe",
    "inkampani",
    "iwebhusayithi",
    "isihloko",
    "umlayezo",
    "amazwana",
    "sesha",
    "ucingo",
    "inombolo yocingo",
    "ikhodi yeposi",
    "usuku lokuzalwa",
    // Portuguese
    "nome",
    "nome completo",
    "primeiro nome",
    "apelido",
    "sobrenome",
    "último nome",
    "endereço de e-mail",
    "endereço",
    "morada",
    "rua",
    "cidade",
    "estado",
    "província",
    "região",
    "país",
    "empresa",
    "site",
    "assunto",
    "mensagem",
    "comentário",
    "comentários",
    "pesquisa",
    "pesquisar",
    "buscar",
    "telefone",
    "celular",
    "número de telefone",
    "código postal",
    "cep",
    "código promocional",
    "data de nascimento",
    "título",
    "resposta",
  ].map(words),
);

const AUTOCOMPLETE_SAFE = new Set([
  "name",
  "honorific-prefix",
  "given-name",
  "additional-name",
  "family-name",
  "honorific-suffix",
  "nickname",
  "email",
  "username",
  "street-address",
  "address-line1",
  "address-line2",
  "address-line3",
  "address-level1",
  "address-level2",
  "address-level3",
  "address-level4",
  "postal-code",
  "country",
  "country-name",
  "organization",
  "organization-title",
  "tel",
  "tel-national",
  "url",
  "bday",
  "bday-day",
  "bday-month",
  "bday-year",
]);
const AUTOCOMPLETE_LEADING = new Set([
  "shipping",
  "billing",
  "home",
  "work",
  "mobile",
  "fax",
  "pager",
]);
const NUMERIC_PHRASES = new Set(
  [
    "postal code",
    "post code",
    "postcode",
    "zip",
    "zip code",
    "code postal",
    "poskode",
    "ikhodi yeposi",
    "codigo postal",
    "cep",
    "phone",
    "phone number",
    "telephone",
    "mobile",
    "mobile number",
    "cell number",
    "cellphone",
    "telefoon",
    "telefoonnommer",
    "selfoon",
    "selfoonnommer",
    "telephone",
    "numero de telephone",
    "ucingo",
    "inombolo yocingo",
    "telefone",
    "celular",
    "numero de telefone",
  ].map(words),
);
const AUTOCOMPLETE_NUMERIC_OK = new Set(["postal-code", "tel", "tel-national"]);

/** The one safe field token of an autocomplete value, or null (never guesses). */
function safeAutocomplete(value) {
  const parts = value.toLowerCase().trim().split(/\s+/u).filter(Boolean);
  let i = 0;
  while (i < parts.length && parts[i].startsWith("section-")) i += 1;
  while (i < parts.length - 1 && AUTOCOMPLETE_LEADING.has(parts[i])) i += 1;
  if (parts.length - i !== 1) return null;
  const token = parts[i];
  return AUTOCOMPLETE_SAFE.has(token) ? token : null;
}

// ---- reading a field -------------------------------------------------------

/** The input types the HTML parser knows. Anything else is a text field. */
const KNOWN_TYPES = new Set([
  "hidden",
  "text",
  "search",
  "tel",
  "url",
  "email",
  "password",
  "date",
  "month",
  "week",
  "time",
  "datetime-local",
  "number",
  "range",
  "color",
  "checkbox",
  "radio",
  "file",
  "submit",
  "image",
  "reset",
  "button",
]);
/** Input types nobody types text into. */
const SKIP_TYPES = new Set([
  "hidden",
  "button",
  "submit",
  "reset",
  "image",
  "checkbox",
  "radio",
  "file",
  "range",
  "color",
]);
const SKIPPED_ATTRIBUTES = new Set(["value", "style", "href", "src"]);
const TEXT_ROLES = new Set(["textbox", "searchbox", "combobox", "spinbutton"]);
// Roles a tabindex element may carry and still not be somewhere to type.
const NON_TEXT_ROLES = new Set([
  "button",
  "link",
  "tab",
  "tablist",
  "tabpanel",
  "menu",
  "menubar",
  "menuitem",
  "menuitemcheckbox",
  "menuitemradio",
  "option",
  "listbox",
  "checkbox",
  "radio",
  "radiogroup",
  "switch",
  "treeitem",
  "tree",
  "row",
  "rowgroup",
  "cell",
  "gridcell",
  "columnheader",
  "rowheader",
  "grid",
  "listitem",
  "list",
  "dialog",
  "alertdialog",
  "region",
  "main",
  "navigation",
  "banner",
  "contentinfo",
  "complementary",
  "article",
  "group",
  "toolbar",
  "img",
  "heading",
  "separator",
  "status",
  "alert",
  "progressbar",
  "slider",
  "tooltip",
  "presentation",
  "none",
]);
const NATIVE_INTERACTIVE = new Set([
  "a",
  "button",
  "summary",
  "details",
  "iframe",
  "frame",
  "audio",
  "video",
  "object",
  "embed",
  "area",
  "label",
]);
// An element with any of these says it is a widget, even at tabindex -1.
const WIDGET_HINTS = [
  "aria-label",
  "aria-labelledby",
  "aria-roledescription",
  "aria-placeholder",
  "aria-multiline",
  "onkeydown",
  "onkeypress",
  "onkeyup",
  "onbeforeinput",
  "oninput",
];
const RESERVED_CUSTOM = new Set([
  "annotation-xml",
  "color-profile",
  "font-face",
  "font-face-src",
  "font-face-uri",
  "font-face-format",
  "font-face-name",
  "missing-glyph",
]);

function attribute(element, name) {
  const value = element.getAttribute(name);
  if (value === null) return "";
  if (value.length > MAX_ATTR) throw new ReadLimit(name);
  return value;
}

/** An attribute that is absent (null) or read whole: over the limit is a read limit. */
function rawAttribute(element, name) {
  const value = element.getAttribute(name);
  if (value === null) return null;
  if (value.length > MAX_ATTR) throw new ReadLimit(name);
  return value;
}

const asciiLower = (text) => text.replace(/[A-Z]/gu, (c) => c.toLowerCase());

/**
 * The input type as the HTML parser sees it: ASCII case-insensitive, no
 * trimming, no Unicode folding, and any value that is not exactly a known
 * keyword is a text field.
 */
function inputType(element) {
  const raw = rawAttribute(element, "type");
  if (raw === null) return "text";
  const lower = asciiLower(raw);
  return KNOWN_TYPES.has(lower) ? lower : "text";
}

function tagOf(element) {
  return String(element.tagName ?? "").toLowerCase();
}

function roleTokens(element) {
  const raw = rawAttribute(element, "role");
  if (raw === null) return [];
  return asciiLower(raw)
    .split(/[\t\n\f\r ]+/u)
    .filter(Boolean);
}

/** contenteditable is on for anything but exactly "false". */
function isEditable(element) {
  const editable = rawAttribute(element, "contenteditable");
  if (editable !== null && asciiLower(editable) !== "false") return true;
  return roleTokens(element).some((t) => TEXT_ROLES.has(t));
}

/** A custom element tag: it has a hyphen and is not a reserved SVG/MathML name. */
function isCustomTag(tag) {
  return tag.includes("-") && !RESERVED_CUSTOM.has(tag);
}

/**
 * A focusable element that is not plainly a button, a link or a layout role
 * may take key presses: it is judged as a field.
 */
function isKeyWidget(element) {
  const tag = tagOf(element);
  if (NATIVE_INTERACTIVE.has(tag)) return false;
  const tabindex = rawAttribute(element, "tabindex");
  if (tabindex === null) return false;
  if (roleTokens(element).some((t) => NON_TEXT_ROLES.has(t))) return false;
  if (tabindex.trim() === "-1")
    return WIDGET_HINTS.some((name) => element.hasAttribute(name));
  return true;
}

/**
 * True for anything a person or an agent can type into or choose in. A field
 * whose attributes are too long to read counts as typable, so it is judged
 * (and handed over) rather than skipped.
 */
export function isTypable(element) {
  try {
    return isTypableStrict(element);
  } catch (error) {
    if (error instanceof ReadLimit) return true;
    throw error;
  }
}

function isTypableStrict(element) {
  const tag = tagOf(element);
  if (tag === "input") return !SKIP_TYPES.has(inputType(element));
  if (tag === "textarea" || tag === "select") return true;
  return isEditable(element) || isKeyWidget(element);
}

function isPasswordLike(element) {
  const raw = rawAttribute(element, "type") ?? "";
  if (raw.toLowerCase().includes("password")) return true;
  return attribute(element, "autocomplete")
    .toLowerCase()
    .split(/\s+/u)
    .some((t) => t === "current-password" || t === "new-password");
}

/** Text of every attribute except the page's own values, names and values both. */
function attributeRaws(element) {
  const attrs = element.attributes;
  if (attrs && attrs.length > MAX_ATTRS) throw new ReadLimit("attributes");
  const parts = [];
  for (const attr of attrs ?? []) {
    if (SKIPPED_ATTRIBUTES.has(attr.name)) continue;
    if (attr.value.length > MAX_ATTR) throw new ReadLimit(attr.name);
    parts.push(attr.name, attr.value);
  }
  return parts;
}

/** A veto that is not a read limit: the page is built in a way nobody can follow. */
class Veto extends Error {
  constructor(reason) {
    super(reason);
    this.reason = reason;
  }
}

function textOf(node) {
  const text = node?.textContent;
  if (typeof text !== "string") return "";
  if (text.length > MAX_LABEL_TEXT) throw new ReadLimit("label");
  return text;
}

/** The root a field lives in: the document, or the shadow root around it. */
function rootOf(element) {
  const root = element.getRootNode?.();
  return typeof root?.getElementById === "function"
    ? root
    : element.ownerDocument;
}

/** What an element says besides its text: its own and its pictures' names. */
function namesInside(node) {
  const out = [];
  const found = node.querySelectorAll?.("[alt], [title], [aria-label]") ?? [];
  if (found.length > MAX_NAMED_DESCENDANTS) throw new ReadLimit("descendants");
  for (const el of found)
    out.push(
      attribute(el, "alt"),
      attribute(el, "title"),
      attribute(el, "aria-label"),
    );
  return out;
}

/**
 * The elements an aria reference attribute points at, read in full: text plus
 * the names inside. A target that is itself labelled by something else is not
 * followed, so it is a veto.
 */
function readRefs(element, name) {
  const ids = attribute(element, name).split(/\s+/u).filter(Boolean);
  if (ids.length > MAX_ID_REFS) throw new ReadLimit(name);
  const root = rootOf(element);
  const out = [];
  for (const id of ids) {
    const target = root?.getElementById(id);
    if (!target) continue;
    if (target.hasAttribute("aria-labelledby"))
      throw new Veto("unclassified_field");
    out.push({
      text: textOf(target),
      own: attribute(target, "aria-label"),
      extras: [attribute(target, "title"), ...namesInside(target)],
    });
  }
  return out;
}

/** The visible labels of a field and the other names that go with them. */
function readLabels(element) {
  const visible = [];
  const extras = [];
  let own = [];
  try {
    own = [...(element.labels ?? [])];
  } catch {
    // A page that breaks its own labels is not read as having none.
    throw new ReadLimit("labels");
  }
  if (own.length > MAX_LABELS) throw new ReadLimit("labels");
  for (const label of own) {
    visible.push(textOf(label), attribute(label, "aria-label"));
    extras.push(...namesInside(label));
  }
  for (const ref of readRefs(element, "aria-labelledby")) {
    visible.push(ref.text, ref.own);
    extras.push(...ref.extras);
  }
  visible.push(attribute(element, "aria-label"));
  return { visible: visible.filter((t) => t.trim() !== ""), extras };
}

const HINT_ATTRIBUTES = [
  "placeholder",
  "aria-placeholder",
  "data-placeholder",
  "title",
];

/** The other things a field says about itself, read for secret signals. */
function readHints(element) {
  const hints = HINT_ATTRIBUTES.map((name) => attribute(element, name));
  const more = [];
  for (const name of ["aria-describedby", "aria-errormessage", "aria-details"])
    for (const ref of readRefs(element, name))
      more.push(ref.text, ref.own, ...ref.extras);
  return { hints, more };
}

/**
 * A sample of a code or a card in a hint: three or more digits, digits in
 * groups, bullets, asterisks or underscores, or no letters at all.
 */
function codeShapedHint(text) {
  const t = strip(text).normalize("NFKC").trim();
  if (t === "") return false;
  if (!/\p{L}/u.test(t)) return true;
  if (/\p{Nd}{3}/u.test(t)) return true;
  if (/\p{Nd}\s+\p{Nd}/u.test(t)) return true;
  return /(?:[*_•●∙·○◦]\s*){3,}/u.test(t);
}

/**
 * The parent's attributes and, when asked, the text written in it. The text is
 * read in full once per scan; over the limit is a read limit, not a pass.
 */
function surroundingRaws(node, withText, ctx) {
  if (!node) return [];
  const cached = ctx.surrounding.get(node);
  if (cached && cached.withText === withText) return cached.raws;
  const raws = attributeRaws(node);
  if (withText) {
    const text = node.textContent;
    if (typeof text === "string") {
      if (text.length > MAX_NEARBY_TEXT) throw new ReadLimit("parent text");
      raws.push(text);
    }
  }
  ctx.surrounding.set(node, { withText, raws });
  return raws;
}

/**
 * What surrounds a field: its parent element, or for a field that sits
 * directly in a shadow root, the text of that root, the attributes of its
 * host and the text around the host. A field with no parent at all is not read, so it is a veto.
 */
function parentRaws(element, ctx) {
  const parent = element.parentElement;
  if (parent) return surroundingRaws(parent, true, ctx);
  const node = element.parentNode;
  if (!node) throw new Veto("unclassified_field");
  const raws = [...surroundingRaws(node, true, ctx)];
  if (node.host) {
    // References do not cross a shadow boundary, but people read across it:
    // the text around the host counts too.
    raws.push(...surroundingRaws(node.host, false, ctx));
    if (node.host.parentElement)
      raws.push(...surroundingRaws(node.host.parentElement, true, ctx));
  }
  return raws;
}

/** Per scan scratch space: parent text is read once per parent, not per field. */
function newContext() {
  return { surrounding: new Map() };
}

function digitShape(element, type) {
  if (type === "number" || type === "tel") return true;
  const inputmode = attribute(element, "inputmode").toLowerCase().trim();
  if (/^(?:numeric|decimal|tel)$/u.test(inputmode)) return true;
  // Any digit class: \d, \p{N}, [:digit:], [0-9], [0123456789].
  const pattern = attribute(element, "pattern");
  if (
    /\\[dD]|\\[pP]\{\s*(?:N|Nd|Number|Decimal_Number)|\[:digit:\]/u.test(
      pattern,
    ) ||
    (pattern.match(/[0-9]/gu) ?? []).length >= 2
  )
    return true;
  const max = Number.parseInt(attribute(element, "maxlength"), 10);
  return Number.isInteger(max) && max >= 1 && max <= 19;
}

/** True when a visible label contradicts what autocomplete says about a number. */
function numericLiftHolds(element, token, visible) {
  if (!AUTOCOMPLETE_NUMERIC_OK.has(token)) return false;
  if (!visible.every((t) => NUMERIC_PHRASES.has(words(t)))) return false;
  if (token === "postal-code") return true;
  // A phone number is not short: a 4 to 8 digit box that calls itself a phone
  // is a code box.
  const raw = attribute(element, "maxlength");
  if (raw === "") return true;
  const max = Number.parseInt(raw, 10);
  return !Number.isInteger(max) || (max >= 9 && max <= 15) || max >= 20;
}

const unsafe = (reason) => ({ safe: false, reason, via: null });
const safe = (via) => ({ safe: true, reason: null, via });

/**
 * Decide whether the agent may type into this field.
 *
 * @param {Element} element
 * @param {{surrounding: Map}} [ctx] scratch shared by one scan
 * @returns {{safe: boolean, reason: string|null, via: string|null}}
 *   reason when not safe: password_input, otp_input, card_form,
 *   unclassified_field or read_limit. via when safe: search, autocomplete,
 *   label or not_a_field.
 */
export function classifyField(element, ctx = newContext()) {
  if (everPassword.has(element)) return unsafe("password_input");
  try {
    if (isPasswordLike(element)) {
      rememberPassword(element);
      return unsafe("password_input");
    }
    const autocomplete = attribute(element, "autocomplete");
    const acTokens = autocomplete.toLowerCase().split(/\s+/u);
    if (acTokens.includes("one-time-code")) return unsafe("otp_input");
    if (acTokens.some((t) => t.startsWith("cc-"))) return unsafe("card_form");
    if (!isTypableStrict(element)) return safe("not_a_field");

    const type = tagOf(element) === "input" ? inputType(element) : "text";
    const { visible, extras } = readLabels(element);
    const phraseLabel =
      visible.length > 0 && visible.every((t) => PHRASES.has(words(t)));

    // Secret signals, everywhere: the field's own attributes, its labels (not
    // a label that is exactly a harmless phrase), its hints, everything its
    // references point at, the pictures in its label, and (unmistakable words
    // only) its parent and its form.
    const { hints, more } = readHints(element);
    if (hints.some(codeShapedHint)) return unsafe("otp_input");
    const own = [
      ...attributeRaws(element),
      ...(phraseLabel ? [] : visible),
      ...hints,
      ...more,
      ...extras,
    ];
    const kind = secretKind(own, false);
    if (kind) return unsafe(kind);
    // What the page pre-filled: only the unmistakable words count there.
    const valueKind = secretKind([attribute(element, "value")], true);
    if (valueKind) return unsafe(valueKind);
    const around = [
      ...parentRaws(element, ctx),
      ...surroundingRaws(element.form, false, ctx),
    ];
    const aroundKind = secretKind(around, true);
    if (aroundKind) return unsafe(aroundKind);
    if (
      isCredentialField({
        role: "textbox",
        inputType: type,
        autocomplete,
        name: signalText(own).plain,
      })
    )
      return unsafe("password_input");

    // Shape: a numeric field is shaped like a code, a card or a PIN.
    const safeToken = safeAutocomplete(autocomplete);
    if (
      digitShape(element, type) &&
      !numericLiftHolds(element, safeToken, visible)
    )
      return unsafe("otp_input");

    if (tagOf(element) === "input" && type === "search") return safe("search");
    if (safeToken !== null) {
      // A username next to a password is part of signing in.
      if (safeToken === "username") {
        const scope = element.form ?? rootOf(element);
        if (scope?.querySelector?.(PASSWORD_SELECTOR))
          return unsafe("password_input");
      }
      return safe("autocomplete");
    }
    if (phraseLabel) return safe("label");
    return unsafe("unclassified_field");
  } catch (error) {
    if (error instanceof ReadLimit) return unsafe("read_limit");
    if (error instanceof Veto) return unsafe(error.reason);
    throw error;
  }
}

// ---- enumeration -----------------------------------------------------------

/**
 * Collect everything on a page (or in a shadow root) that could take typing,
 * and every frame. A defined custom element with no readable shadow root may
 * hold a closed one, so it sets `unreadable`.
 *
 * @param {Document|ShadowRoot} root
 * @param {{fields: Element[], frames: Element[], elements: number,
 *   tooLarge: boolean, unreadable: string|null}} acc
 * @param {number} [depth]
 */
export function collectFields(root, acc, depth = 0) {
  if (depth > MAX_SHADOW_DEPTH) {
    acc.unreadable = "shadow_unreadable";
    return;
  }
  for (const el of root.querySelectorAll("*")) {
    acc.elements += 1;
    if (acc.elements > MAX_ELEMENTS) {
      acc.tooLarge = true;
      return;
    }
    const tag = tagOf(el);
    if (
      tag === "iframe" ||
      tag === "frame" ||
      tag === "object" ||
      tag === "embed"
    ) {
      acc.frames.push(el);
      continue;
    }
    if (
      tag === "input" ||
      tag === "textarea" ||
      tag === "select" ||
      isTypable(el)
    ) {
      acc.fields.push(el);
      if (acc.fields.length > MAX_FIELDS) {
        acc.tooLarge = true;
        return;
      }
    }
    if (el.shadowRoot) {
      collectFields(el.shadowRoot, acc, depth + 1);
      if (acc.tooLarge) return;
    } else if (isCustomTag(tag)) {
      // Defined, yet no shadow root to see: it may be closed.
      const registry = el.ownerDocument?.defaultView?.customElements;
      if (registry?.get(tag)) acc.unreadable = "shadow_unreadable";
    }
  }
}

/** An empty accumulator for {@link collectFields}. */
export function newCollection() {
  return {
    fields: [],
    frames: [],
    elements: 0,
    tooLarge: false,
    unreadable: null,
  };
}

/** Scratch space for classifying many fields of one page. */
export const newScan = newContext;
