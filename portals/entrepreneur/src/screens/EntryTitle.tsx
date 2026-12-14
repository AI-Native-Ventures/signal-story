import { PageTitle } from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";

// Text has no library component yet, so the line under the title takes the type tokens: the boards' 17 over 24 muted
// line is the phone lede role.
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};

export type EntryTitleProps = {
  /** The space between the parts, from the spacing scale. The boards use 8, 10 or 12. */
  gap: 8 | 10 | 12;
  title: string;
  /** The grey line under the title. */
  lede?: ReactNode;
  /** Something drawn above the title (a badge, the round tick). */
  lead?: ReactNode;
};

/**
 * The block every entry screen (apply, confirm the number, sign in, the answer pages) opens with: the one h1 and the
 * grey line under it, with perhaps a badge or a tick above.
 */
export function EntryTitle({ gap, title, lede, lead }: EntryTitleProps) {
  return (
    <div
      style={{
        display: "flex",
        flexDirection: "column",
        gap: `var(--ss-space-${gap})`,
      }}
    >
      {lead}
      <PageTitle surface="phone">{title}</PageTitle>
      {lede === undefined ? null : <p style={LEDE}>{lede}</p>}
    </div>
  );
}
