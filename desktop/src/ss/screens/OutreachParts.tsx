import { t } from "@signal-story/i18n";
import { AdminNav, Button } from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";

// Pieces the two Outreach admin screens (admin/Batch, admin/StopList) share. Arrangements only: every look comes from
// the library or from tokens. The frame is local because the library's AdminShell is at least 100vh high and these
// boards are 1040 and 860 high (a known library gap, to be swapped back when the harness task lands).

const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  boxSizing: "content-box",
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const MAIN: CSSProperties = {
  flex: "999 1 35rem",
  minWidth: 0,
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-layout-admin-page-gap)",
  padding: "var(--ss-layout-admin-page-padding)",
  background: "var(--ss-color-page)",
};

/** The admin frame with "Outreach" current: the rail beside the page, at least `minHeight` high (the board's height). */
export function OutreachFrame({
  minHeight,
  children,
}: {
  minHeight: number;
  children: ReactNode;
}) {
  return (
    <div style={{ ...ROOT, minHeight }}>
      <AdminNav active="outreach" counts={{ needs: 5 }} />
      <main style={MAIN}>{children}</main>
    </div>
  );
}

/** A row of stat tiles: each takes an equal share (at least 200) and the tile fills its height. */
export function StatRow({ children }: { children: ReactNode }) {
  return (
    <div
      style={{ display: "flex", flexWrap: "wrap", gap: "var(--ss-space-16)" }}
    >
      {children}
    </div>
  );
}

/** One slot in a `StatRow`: a grid, so the tile inside stretches to the slot on both axes. */
export function StatSlot({ children }: { children: ReactNode }) {
  return (
    <div style={{ flex: "1 1 200px", minWidth: 0, display: "grid" }}>
      {children}
    </div>
  );
}

export type PageVm = { from: number; to: number; total: number };

/**
 * "1 to 6 of 30" with Previous and Next, under a table. The boards draw both buttons in the enabled look on page 1,
 * so the look is kept; Previous on the first page and Next on the last page do nothing.
 */
export function Pager({
  page,
  onPage,
}: {
  page: PageVm;
  onPage?: (direction: "previous" | "next") => void;
}) {
  return (
    <div
      style={{
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        fontSize: "var(--ss-type-admin-meta-size)",
        color: "var(--ss-color-muted)",
      }}
    >
      <span>
        {t("outreach.pager.range", {
          from: page.from,
          to: page.to,
          total: page.total,
        })}
      </span>
      <div style={{ display: "flex", gap: "var(--ss-space-8)" }}>
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => {
            if (page.from > 1) onPage?.("previous");
          }}
        >
          {t("outreach.pager.previous")}
        </Button>
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => {
            if (page.to < page.total) onPage?.("next");
          }}
        >
          {t("outreach.pager.next")}
        </Button>
      </div>
    </div>
  );
}
