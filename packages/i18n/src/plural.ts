// Languages the app ships. A locale tag with a region ("fr-ZA") uses its language.
export type Locale = "en" | "fr";

/** The language of a locale tag, or an error for a language the app does not ship. */
export function languageOf(locale: string): Locale {
  const language = locale.split(/[-_]/, 1)[0]?.toLowerCase();
  if (language === "en" || language === "fr") return language;
  throw new Error(`unsupported locale: ${locale}`);
}

export type PluralForms = { one: string; other: string };

/**
 * The right word form for a count. English uses the singular for exactly 1 (so 0 is plural).
 * French uses the singular for 0 and 1 and for anything between them and 2 (so 0 is singular).
 * Written by hand, not through Intl, so every machine gives the same answer.
 */
export function plural(n: number, forms: PluralForms, locale: string): string {
  const count = Math.abs(n);
  const singular = languageOf(locale) === "fr" ? count < 2 : count === 1;
  return singular ? forms.one : forms.other;
}
