import type { CSSProperties, ReactNode } from "react";

/** Chrome lays boxes out on a 1/64 px grid and drops the remainder. */
const snap = (n: number) => Math.floor(n * 64) / 64;

export type FlexItem = { grow: number; basis: number };

/**
 * The widths a one-line flex row gives its items when they all grow and none holds text that sets its size
 * (the boards' cards sit in rows like `flex: 2 1 560px` next to `flex: 1 1 320px`, 16 apart). The board width of
 * such a card is a layout rule, not a measurement: it comes from these numbers on any platform. Every item but
 * the last takes its snapped share; the last takes what is left, as Chrome does.
 */
export function flexWidths(total: number, gap: number, items: readonly FlexItem[]): number[] {
  const free = total - gap * (items.length - 1) - items.reduce((sum, i) => sum + i.basis, 0);
  const growSum = items.reduce((sum, i) => sum + i.grow, 0);
  const widths = items.map((i) => snap(i.basis + (free * i.grow) / growSum));
  const lastIndex = widths.length - 1;
  widths[lastIndex] = total - gap * lastIndex - widths.slice(0, lastIndex).reduce((a, b) => a + b, 0);
  return widths;
}

/** A card on the admin boards: 20 padding and a 1px border on each side, so the content is 42 narrower. */
export const CARD_INSET = 42;

/** The admin main column: the page is 1440 wide, the nav takes 232, the page padding 32 on each side. */
export const ADMIN_MAIN = 1144;

/** The phone body: 390 wide with 20 padding on each side. */
export const PHONE_BODY = 350;

type CallLog = { __ssCalls?: string[] };

/** A handler that writes the story id to `window.__ssCalls`. Disabled stories expect the log to stay empty. */
export function record(id: string): (...args: unknown[]) => void {
  return () => {
    const log = window as unknown as CallLog;
    log.__ssCalls = [...(log.__ssCalls ?? []), id];
  };
}

/**
 * A box that is as wide as its own content, like a flex item in a row. The boards draw titles and other text
 * as flex items, so their width comes from the text and the same text gives the same width on any platform.
 */
export function Fit({ children }: { children: ReactNode }) {
  return <div style={{ display: "flex", width: "fit-content" }}>{children}</div>;
}

const PILL: Record<string, { background: string; color: string }> = {
  danger: { background: "#FDECEC", color: "#8E1B1B" },
  success: { background: "#EAF6E3", color: "#2F5A1F" },
};

/**
 * The status pill a table cell draws on the board. Story-only markup copied from the board: Task 13 owns
 * the Badge component, so this one is not exported and not part of the library.
 */
export function Pill({ tone, children }: { tone: keyof typeof PILL; children: ReactNode }) {
  const look = PILL[tone];
  const style: CSSProperties = {
    flex: "none",
    padding: "3px 10px",
    borderRadius: 8,
    background: look?.background,
    fontSize: 13,
    fontWeight: 700,
    color: look?.color,
    whiteSpace: "nowrap",
  };
  return <span style={style}>{children}</span>;
}

/** The two-line first cell on the admin tables: a bold name over a muted 13px line. */
export function NameCell({ name, sub }: { name: string; sub: string }) {
  return (
    <>
      <span style={{ display: "block", fontWeight: 700 }}>{name}</span>
      <span style={{ display: "block", fontSize: 13, color: "#4B4B54" }}>{sub}</span>
    </>
  );
}
