import {
  Badge,
  type BadgeTone,
  Card,
  HairlineRow,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, memo } from "react";
import type {
  SearchChipTone,
  SearchGroupVm,
  SearchTarget,
} from "./SearchScreen.vm.ts";

// One group of matches (Clients, Leads, Messages): a card with a list of rows, each row one link.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const TONE: Record<SearchChipTone, BadgeTone> = {
  success: "success",
  info: "info",
  neutral: "neutral",
  attention: "attention",
};

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const BLOCK: CSSProperties = { display: "block" };
const TITLE: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const LINE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

export type ResultGroupProps = {
  group: SearchGroupVm;
  /** Where a row's link goes (the `href`), so a click with Cmd or Ctrl opens it in a new tab. */
  hrefFor: (target: SearchTarget) => string;
  /** Called once for a plain left click on a row. Must keep the same identity from one render to the next. */
  onOpen: (target: SearchTarget) => void;
};

/**
 * Drawn again only when its own group, `hrefFor` or `onOpen` change, so typing in the search field (which changes
 * none of them) does not touch the rows.
 */
export const ResultGroup = memo(function ResultGroup({
  group,
  hrefFor,
  onOpen,
}: ResultGroupProps) {
  return (
    <Card title={group.title}>
      <ul aria-label={group.title} style={LIST}>
        {group.rows.map((row) => (
          <li key={row.id} style={BLOCK}>
            <HairlineRow
              as="a"
              href={hrefFor(row.target)}
              surface="admin"
              padding={12}
              inheritText
              onClick={(event: MouseEvent<HTMLAnchorElement>) => {
                // A modified click (Cmd, Ctrl, Shift) is the browser's: it opens the link in a new tab.
                if (!isPlainLeftClick(event)) return;
                event.preventDefault();
                onOpen(row.target);
              }}
            >
              <span>
                <span style={TITLE}>{row.title}</span>
                <span style={LINE}>{row.line}</span>
              </span>
              <Badge tone={TONE[row.chipTone ?? "neutral"]}>{row.chip}</Badge>
            </HairlineRow>
          </li>
        ))}
      </ul>
    </Card>
  );
});
