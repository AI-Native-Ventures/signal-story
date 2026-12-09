import { t } from "@signal-story/i18n";
import { type PillLink, PillNav } from "@signal-story/ui";
import type { MouseEvent } from "react";

// The five pages every Browser screen shares (Now, Approvals, Sites and sign-ins, Rules, History). The boards draw them as
// a row of 36 high pills with the count after the word ("Approvals 16"), which is the library's PillNav. The open page
// and the counts come from props alone; nothing is kept here.

export type BrowserTabId = "now" | "approvals" | "sites" | "rules" | "history";

/** The counts the boards show: how many jobs are running now, how many approvals are waiting. */
export type BrowserTabCounts = { now?: number; approvals?: number };

const PAGES: readonly BrowserTabId[] = [
  "now",
  "approvals",
  "sites",
  "rules",
  "history",
];

/** A count of nothing is not drawn (the boards draw a number only when there is one to read). */
function shown(count: number | undefined): number | undefined {
  return count !== undefined && count > 0 ? count : undefined;
}

function items(counts: BrowserTabCounts): PillLink[] {
  return PAGES.map((id) => ({
    id,
    label: t(`p6.browserTabs.${id}`),
    // In-page placeholder hrefs until the routes are wired.
    href: `#browser/${id}`,
    count: id === "now" || id === "approvals" ? shown(counts[id]) : undefined,
  }));
}

/** The five labels in board order, with the count after the word when there is one: "Now 3". */
export function browserTabLabels(counts: BrowserTabCounts): string[] {
  return items(counts).map((item) =>
    item.count === undefined ? item.label : `${item.label} ${item.count}`,
  );
}

export type BrowserTabsProps = {
  /** The page on screen. */
  active: BrowserTabId;
  counts: BrowserTabCounts;
  /** A plain left click on a page. A Cmd, Ctrl or Shift click is left to the browser (a new tab). */
  onNavigate?: (id: BrowserTabId, event: MouseEvent<HTMLElement>) => void;
};

/** The row of Browser pages with their count badges. */
export function BrowserTabs({ active, counts, onNavigate }: BrowserTabsProps) {
  return (
    <PillNav
      label={t("p6.browserTabs.label")}
      items={items(counts)}
      active={active}
      onNavigate={(id, event) => onNavigate?.(id as BrowserTabId, event)}
    />
  );
}
