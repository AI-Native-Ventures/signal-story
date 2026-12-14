// The portal's language. Strings come from @signal-story/i18n (the ss-entrepreneur folder, found by the build's resolve
// condition "ss-entrepreneur": locales/ss-entrepreneur/<file>.en.json as entrepreneur.<file>.*); English only until
// Phase 6. A screen imports { t } from "@signal-story/i18n" itself; this file only keeps the page's `lang` honest.

/** The languages a person can choose on the Language board: English and French (French strings arrive in Phase 6). */
const LANGUAGES = new Set(["en", "fr"]);

/** The value for <html lang>: the person's language, or English for an unknown or missing one. */
export function htmlLang(language: string | null | undefined): string {
  const code = (language ?? "").trim().toLowerCase();
  return LANGUAGES.has(code) ? code : "en";
}

/** Put the person's language on the page (screen readers pronounce by it). */
export function applyLanguage(language: string | null | undefined, doc: Pick<Document, "documentElement"> = document): void {
  doc.documentElement.lang = htmlLang(language);
}
