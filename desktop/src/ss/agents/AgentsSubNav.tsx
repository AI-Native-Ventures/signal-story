import { t } from "@signal-story/i18n";
import { type TabLink, UnderlineTabs } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";

// The five pages every Agents screen shares (Overview, Budgets and schedules, Tools, Browser, How much they ask), drawn on
// the boards as a row of underline tabs under the page title. Library parts only: UnderlineTabs does the drawing, the
// link semantics (`aria-current="page"` on the open one) and the modified-click rule. The open page comes from the
// `active` prop alone; nothing is kept here.

export type AgentsSubNavId =
  | "overview"
  | "control"
  | "tools"
  | "browser"
  | "autonomy";

/** The pages in the order the boards draw them. Hrefs are in-page placeholders until the routes are wired. */
const PAGES: readonly AgentsSubNavId[] = [
  "overview",
  "control",
  "tools",
  "browser",
  "autonomy",
];

function items(): TabLink[] {
  return PAGES.map((id) => ({
    id,
    label: t(`p6.agentsSubNav.${id}`),
    href: `#agents/${id}`,
  }));
}

/** The five labels in board order. */
export function agentsSubNavLabels(): string[] {
  return items().map((item) => item.label);
}

export type AgentsSubNavProps = {
  /** The page on screen. */
  active: AgentsSubNavId;
  /** A plain left click on a page. A Cmd, Ctrl or Shift click is left to the browser (a new tab). */
  onNavigate?: (id: AgentsSubNavId, event: MouseEvent<HTMLElement>) => void;
};

// On every Agents board the row sits 8 closer to the title than the page's 20 gap.
const PULL_UP: CSSProperties = { marginTop: "calc(-1 * var(--ss-space-8))" };

/** The row of Agents pages under the page title. */
export function AgentsSubNav({ active, onNavigate }: AgentsSubNavProps) {
  return (
    <div style={PULL_UP}>
      <UnderlineTabs
        label={t("p6.agentsSubNav.label")}
        items={items()}
        active={active}
        onNavigate={(id, event) => onNavigate?.(id as AgentsSubNavId, event)}
      />
    </div>
  );
}
