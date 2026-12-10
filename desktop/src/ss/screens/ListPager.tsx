import { t } from "@signal-story/i18n";
import { Button } from "@signal-story/ui";
import type { CSSProperties } from "react";

// The pager under a table card: where the page is ("1 to 6 of 6") and Previous and Next. The lists use keyset pages, so a
// button is on only when the server gave a cursor in that direction (`hasPrevious`, `hasNext`).

const BAR: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const BUTTONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };

export type ListPagerProps = {
  from: number;
  to: number;
  total: number;
  hasPrevious: boolean;
  hasNext: boolean;
  onPrevious?: () => void;
  onNext?: () => void;
};

export function ListPager({
  from,
  to,
  total,
  hasPrevious,
  hasNext,
  onPrevious,
  onNext,
}: ListPagerProps) {
  return (
    <div style={BAR}>
      <span>{t("p4.pager.range", { from, to, total })}</span>
      <div style={BUTTONS}>
        <Button
          size="admin-34"
          variant="secondary"
          disabled={!hasPrevious}
          onClick={() => onPrevious?.()}
        >
          {t("p4.pager.previous")}
        </Button>
        <Button
          size="admin-34"
          variant="secondary"
          disabled={!hasNext}
          onClick={() => onNext?.()}
        >
          {t("p4.pager.next")}
        </Button>
      </div>
    </div>
  );
}
