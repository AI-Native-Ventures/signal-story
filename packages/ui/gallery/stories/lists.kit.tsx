import type { ReactNode } from "react";

/** Chrome lays boxes out on a 1/64 px grid and drops the remainder. */
export const snap = (n: number) => Math.floor(n * 64) / 64;

export type FlexItem = { grow: number; basis: number };

/**
 * The widths a one-line flex row gives its items when they all grow and none holds text that sets its size
 * (the boards' cards sit in rows like `flex: 2 1 560px` next to `flex: 1 1 320px`, 16 apart). The board width of
 * such a card is a layout rule, not a measurement: it comes from these numbers on any platform. Every item but
 * the last takes its snapped share; the last takes what is left, as Chrome does.
 */
export function flexWidths(total: number, gap: number, items: readonly FlexItem[]): number[] {
  const free = total - gap * (items.length - 1) - items.reduce((sum, i) => sum + i.basis, 0);
  // With no free space the items would shrink (or the row wrap), and the shares below are not what Chrome draws.
  if (free < 0) throw new Error(`flexWidths: ${total} is too narrow for these bases (free space ${free}), the row would shrink or wrap`);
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

/** The two-line first cell on the admin tables: a bold name over a muted 13px line. */
export function NameCell({ name, sub }: { name: string; sub: string }) {
  return (
    <>
      <span style={{ display: "block", fontWeight: 700 }}>{name}</span>
      <span style={{ display: "block", fontSize: 13, color: "#4B4B54" }}>{sub}</span>
    </>
  );
}
