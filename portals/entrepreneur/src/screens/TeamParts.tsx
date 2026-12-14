import { Icon, Panel } from "@signal-story/ui";
import type { CSSProperties, MouseEvent, ReactNode } from "react";

/**
 * Small layout pieces the clients, earnings, guide and account screens share. Text has no library component yet, so the
 * pieces take the phone type tokens (the board's 15 over 22 paragraph is `body-sm`, 17 over 24 is `lede`). No strings
 * live here: every word is passed in already translated.
 */

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };

const LEDE_SMALL: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-muted)",
};

const LEDE_LARGE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  fontWeight: "var(--ss-type-phone-lede-weight)",
  color: "var(--ss-color-muted)",
};

/** One muted line of text under a title. `large` is the 17 over 24 lede, the default the 15 over 22. */
export function Lede({
  children,
  large = false,
}: {
  children: ReactNode;
  large?: boolean;
}) {
  return <p style={large ? LEDE_LARGE : LEDE_SMALL}>{children}</p>;
}

/** The page title block: the h1 and, under it, one muted line. `large` is the 17 over 24 lede, the default the 15 over 22. */
export function TitleBlock({
  title,
  lede,
  large = false,
}: {
  title: ReactNode;
  lede?: ReactNode;
  large?: boolean;
}) {
  return (
    <div
      style={{
        ...COLUMN,
        gap: large ? "var(--ss-space-8)" : "var(--ss-space-4)",
      }}
    >
      <h1 style={H1}>{title}</h1>
      {lede === undefined ? null : (
        <p style={large ? LEDE_LARGE : LEDE_SMALL}>{lede}</p>
      )}
    </div>
  );
}

const H1: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-h1-phone-size)",
  lineHeight: "var(--ss-type-h1-phone-line-height)",
  fontWeight: "var(--ss-type-h1-phone-weight)",
  letterSpacing: "var(--ss-type-h1-phone-tracking)",
};

const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
};

/** The small bold muted line over a list ("YOUR STEPS"). The words are written in capitals in the string. */
export function SectionLabel({ children }: { children: ReactNode }) {
  return <span style={LABEL}>{children}</span>;
}

const DETAIL_ROW: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
};

export type DetailRow = {
  id: string;
  label: ReactNode;
  value: ReactNode;
  /** The value in the bold 700 instead of the semibold 600 (the "You earn" line). */
  strong?: boolean;
};

/** A grey panel of label and value rows: the muted label at the left, the semibold value at the right. */
export function DetailPanel({ rows }: { rows: readonly DetailRow[] }) {
  return (
    <Panel surface="phone" gap={8}>
      {rows.map((row) => {
        const weight = row.strong
          ? "var(--ss-type-phone-strong-weight)"
          : "var(--ss-type-phone-item-title-weight)";
        return (
          <div key={row.id} style={DETAIL_ROW}>
            <span style={{ color: "var(--ss-color-muted)" }}>{row.label}</span>
            <span
              style={{
                fontWeight: weight,
                textAlign: "right",
              }}
            >
              {row.value}
            </span>
          </div>
        );
      })}
    </Panel>
  );
}

const ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-12) 0",
  color: "var(--ss-color-ink)",
  textDecoration: "none",
};

const ROW_TEXT: CSSProperties = { ...COLUMN, flex: 1, minWidth: 0 };

const ROW_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};

const ROW_CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
  color: "var(--ss-color-muted)",
};

export type TeamRowProps = {
  title: ReactNode;
  caption?: ReactNode;
  /** Drawn between the text and the chevron: an amount, a badge. */
  trailing?: ReactNode;
  /** A link row gets a chevron. Without it the row is plain text. */
  href?: string;
  onClick?: (event: MouseEvent<HTMLElement>) => void;
  /** The hairline under the row. The last row of a list leaves it off. */
  ruled?: boolean;
};

/** A two line list row: a name and a muted line, something at the right, a chevron when it opens a page. */
export function TeamRow({
  title,
  caption,
  trailing,
  href,
  onClick,
  ruled = true,
}: TeamRowProps) {
  const style: CSSProperties = ruled
    ? { ...ROW, borderBottom: "var(--ss-border-hairline)" }
    : ROW;
  const body = (
    <>
      <span style={ROW_TEXT}>
        <span style={ROW_TITLE}>{title}</span>
        {caption === undefined ? null : (
          <span style={ROW_CAPTION}>{caption}</span>
        )}
      </span>
      {trailing}
      {href === undefined ? null : (
        <span
          style={{
            display: "flex",
            flex: "none",
            color: "var(--ss-color-muted)",
          }}
        >
          <Icon name="chevron-right" size={20} />
        </span>
      )}
    </>
  );
  if (href === undefined) return <div style={style}>{body}</div>;
  return (
    <a href={href} onClick={onClick} style={style}>
      {body}
    </a>
  );
}
