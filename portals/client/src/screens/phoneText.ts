import type { CSSProperties } from "react";

// Text has no library component yet, so the client screens take the type tokens. Each style is a size and line height
// from one phone role and a weight from the role that has the board's weight (the boards mix them, e.g. 16 over 24 at 600).
// Colours are the ink and muted tokens. Shared by the Phase 4 client screens so one board value is written once.

/** 16 over 24, regular: a fact row's label and value base. */
export const BODY: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
  fontWeight: "var(--ss-type-phone-body-weight)",
};
/** 16 over 24, semibold. */
export const BODY_SEMI: CSSProperties = {
  ...BODY,
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
/** 16 over 24, bold. */
export const BODY_BOLD: CSSProperties = {
  ...BODY,
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
/** 16 over 22, semibold: the title of a row. */
export const ROW_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-option-title-size)",
  lineHeight: "var(--ss-type-phone-option-title-line-height)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
/** 17 over 24, bold: the title of a card. */
export const CARD_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  lineHeight: "var(--ss-type-phone-strong-line-height)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
/** 17 over 24, semibold: the title of a step. */
export const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
/** 17 over 24, regular, muted: the line under the page title. */
export const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  fontWeight: "var(--ss-type-phone-lede-weight)",
  color: "var(--ss-color-muted)",
};
/** 15 over 22, regular: a paragraph. */
export const PARAGRAPH: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-ink)",
};
/** 15 over 22, bold. */
export const PARAGRAPH_BOLD: CSSProperties = {
  ...PARAGRAPH,
  fontWeight: "var(--ss-type-phone-name-weight)",
};
/** 14 over 20, regular, muted: the line under a title. */
export const CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
  color: "var(--ss-color-muted)",
};
export const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
/** 15 over 22, regular, muted: the small line under a page title. */
export const LEDE_SMALL: CSSProperties = {
  ...PARAGRAPH,
  color: "var(--ss-color-muted)",
};
/** The h1 block with a small lede, 6 apart (Details, BrandPick). */
export const TITLE_BLOCK_6: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 6,
};
/** 15, semibold, normal line height: the small label over a group of choices. */
export const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "normal",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};

/** The h1 block of a screen with a lede under it: 8 apart. */
export const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
