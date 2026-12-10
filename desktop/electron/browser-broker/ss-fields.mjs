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
 * Pure functions over DOM elements; no timers, no state except a WeakSet of
 * elements that were ever passwords.
 */

const MAX_ATTR = 500;
const MAX_ATTRS = 64;
const MAX_ID_REFS = 10;
const MAX_LABELS = 8;
const MAX_LABEL_TEXT = 500;
const MAX_NEARBY_TEXT = 1000;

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

/**
 * Accents removed, width and look-alike letters folded to plain Latin, hidden
 * format characters dropped, lower case. Used for every comparison.
 */
export function fold(text) {
  const base = text
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .normalize("NFKC")
    .replace(/\p{Cf}/gu, "")
    .toLowerCase();
  let out = "";
  for (const ch of base) out += CONFUSABLES.get(ch) ?? ch;
  return out;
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
    text
      .replace(/([\p{Ll}\p{N}])(\p{Lu})/gu, "$1 $2")
      .replace(/(\p{Lu}+)(\p{Lu}\p{Ll})/gu, "$1 $2")
      .replace(/(\p{L})(\p{N})/gu, "$1 $2")
      .replace(/(\p{N})(\p{L})/gu, "$1 $2"),
  );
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

/** The kind of secret a folded text carries, or null. */
function secretKind(text, strongOnly) {
  const t = text.replace(HARMLESS_CODES, " ");
  if ((strongOnly ? PASSWORD_STRONG : PASSWORD_ALL).test(t))
    return "password_input";
  if ((strongOnly ? CARD_STRONG : CARD_ALL).test(t)) return "card_form";
  if ((strongOnly ? OTP_STRONG : OTP_ALL).test(t)) return "otp_input";
  return null;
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

function attribute(element, name) {
  const value = element.getAttribute(name);
  if (value === null) return "";
  if (value.length > MAX_ATTR) throw new ReadLimit(name);
  return value;
}

function typeOf(element) {
  return attribute(element, "type").toLowerCase().trim();
}

function tagOf(element) {
  return String(element.tagName ?? "").toLowerCase();
}

function isEditable(element) {
  const editable = element.getAttribute("contenteditable");
  if (editable !== null && editable.trim().toLowerCase() !== "false")
    return true;
  return /^(?:textbox|searchbox|combobox)$/iu.test(
    element.getAttribute("role") ?? "",
  );
}

/** True for anything a person or an agent can type into or choose in. */
export function isTypable(element) {
  const tag = tagOf(element);
  if (tag === "input") return !SKIP_TYPES.has(typeOf(element));
  if (tag === "textarea" || tag === "select") return true;
  return isEditable(element);
}

function isPasswordLike(element) {
  if (typeOf(element).includes("password")) return true;
  return attribute(element, "autocomplete")
    .toLowerCase()
    .split(/\s+/u)
    .some((t) => t === "current-password" || t === "new-password");
}

/** Text of every attribute except the page's own values, names and values both. */
function attributeText(element) {
  const attrs = element.attributes;
  if (attrs && attrs.length > MAX_ATTRS) throw new ReadLimit("attributes");
  const parts = [];
  for (const attr of attrs ?? []) {
    if (SKIPPED_ATTRIBUTES.has(attr.name)) continue;
    if (attr.value.length > MAX_ATTR) throw new ReadLimit(attr.name);
    parts.push(attributeWords(attr.name), attributeWords(attr.value));
  }
  return parts.join(" ");
}

function textOf(node) {
  const text = node?.textContent;
  if (typeof text !== "string") return "";
  if (text.length > MAX_LABEL_TEXT) throw new ReadLimit("label");
  return text;
}

/** The visible labels of a field and the text of the images inside them. */
function readLabels(element) {
  const visible = [];
  const alts = [];
  let own = [];
  try {
    own = [...(element.labels ?? [])];
  } catch {
    own = [];
  }
  if (own.length > MAX_LABELS) throw new ReadLimit("labels");
  for (const label of own) {
    visible.push(textOf(label));
    for (const img of label.querySelectorAll?.("[alt], [title]") ?? [])
      alts.push(attribute(img, "alt"), attribute(img, "title"));
  }
  const ids = attribute(element, "aria-labelledby")
    .split(/\s+/u)
    .filter(Boolean);
  if (ids.length > MAX_ID_REFS) throw new ReadLimit("aria-labelledby");
  for (const id of ids) {
    const target = element.ownerDocument?.getElementById(id);
    if (!target) continue;
    // A label that is itself labelled by something else is not followed.
    if (target.hasAttribute("aria-labelledby"))
      visible.push("\u0000unresolved");
    else visible.push(textOf(target));
  }
  const aria = attribute(element, "aria-label");
  if (aria) visible.push(aria);
  return { visible: visible.filter((t) => t.trim() !== ""), alts };
}

/** The other things a field says about itself, read for secret signals. */
function otherText(element) {
  const parts = [
    attribute(element, "placeholder"),
    attribute(element, "title"),
  ];
  for (const name of ["aria-describedby"]) {
    const ids = attribute(element, name).split(/\s+/u).filter(Boolean);
    if (ids.length > MAX_ID_REFS) throw new ReadLimit(name);
    for (const id of ids)
      parts.push(textOf(element.ownerDocument?.getElementById(id)));
  }
  return parts;
}

/** A parent or a form: only the unmistakable words count there. */
function surroundingText(node, withText) {
  if (!node) return "";
  try {
    const own = attributeText(node);
    if (!withText) return own;
    // The words written next to the field, first part only: a sentence like
    // "we sent a verification code" beside a field is a veto, never a pass.
    const text = String(node.textContent ?? "").slice(0, MAX_NEARBY_TEXT);
    return `${own} ${words(text)}`;
  } catch (error) {
    if (error instanceof ReadLimit) throw error;
    return "";
  }
}

function digitShape(element, type) {
  const inputmode = attribute(element, "inputmode").toLowerCase().trim();
  if (type === "number" || type === "tel") return true;
  if (/^(?:numeric|decimal|tel)$/u.test(inputmode)) return true;
  if (/\\d|0-9/u.test(attribute(element, "pattern"))) return true;
  const raw = attribute(element, "maxlength");
  const max = Number.parseInt(raw, 10);
  return (
    Number.isInteger(max) &&
    ((max >= 1 && max <= 8) || (max >= 12 && max <= 19))
  );
}

const unsafe = (reason) => ({ safe: false, reason, via: null });
const safe = (via) => ({ safe: true, reason: null, via });

/**
 * Decide whether the agent may type into this field.
 *
 * @param {Element} element
 * @returns {{safe: boolean, reason: string|null, via: string|null}}
 *   reason when not safe: password_input, otp_input, card_form,
 *   unclassified_field or read_limit. via when safe: search, autocomplete,
 *   label or not_a_field.
 */
export function classifyField(element) {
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
    if (!isTypable(element)) return safe("not_a_field");

    const type = typeOf(element);
    const { visible, alts } = readLabels(element);
    const phraseLabel =
      visible.length > 0 && visible.every((t) => PHRASES.has(words(t)));

    // Secret signals, everywhere: the field's own attributes, its labels (not
    // a label that is exactly a harmless phrase), its placeholder and hints,
    // the pictures in its label, and (unmistakable words only) its parent and
    // its form.
    const hints = otherText(element);
    // A sample of digits ("000000", "1234 5678 9012 3456") in a hint is a code or a card.
    if (hints.some((t) => /\d{4}/u.test(fold(t)))) return unsafe("otp_input");
    const own = [
      attributeText(element),
      ...(phraseLabel ? [] : visible.map(words)),
      ...hints.map(attributeWords),
      ...alts.map(words),
    ].join(" ");
    const kind = secretKind(own, false);
    if (kind) return unsafe(kind);
    const around = [
      surroundingText(element.parentElement, true),
      surroundingText(element.form, false),
    ].join(" ");
    const aroundKind = secretKind(around, true);
    if (aroundKind) return unsafe(aroundKind);
    if (
      isCredentialField({
        role: "textbox",
        inputType: type,
        autocomplete,
        name: own,
      })
    )
      return unsafe("password_input");

    // Shape: a numeric field is shaped like a code, a card or a PIN.
    const safeToken = safeAutocomplete(autocomplete);
    if (digitShape(element, type)) {
      // Autocomplete may lift the shape, but only if no visible label
      // contradicts it ("Promo code" with autocomplete=postal-code is not).
      const lifted =
        AUTOCOMPLETE_NUMERIC_OK.has(safeToken) &&
        visible.every((t) => NUMERIC_PHRASES.has(words(t)));
      if (!lifted) return unsafe("otp_input");
    }

    if (tagOf(element) === "input" && type === "search") return safe("search");
    if (safeToken !== null) {
      // A username next to a password is part of signing in.
      if (safeToken === "username") {
        const scope = element.form ?? element.ownerDocument;
        if (scope?.querySelector?.(PASSWORD_SELECTOR))
          return unsafe("password_input");
      }
      return safe("autocomplete");
    }
    if (phraseLabel) return safe("label");
    return unsafe("unclassified_field");
  } catch (error) {
    if (error instanceof ReadLimit) return unsafe("read_limit");
    throw error;
  }
}
