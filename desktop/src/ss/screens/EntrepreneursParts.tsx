import { t } from "@signal-story/i18n";
import {
  Avatar,
  Button,
  HairlineRow,
  isPlainLeftClick,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import { initials } from "./entrepreneursFormat.ts";

// The small parts the Entrepreneurs pages share (People, one person, Support, Applications, one application): the label and
// value rows of a card, a name over its place, and a person's picture beside their name. Library parts only; the look of
// each is the library's, this file only puts them in the shapes the boards repeat.

const LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

export type PairRow = {
  id: string;
  /** The muted words at the left. A badge can follow them. */
  label: ReactNode;
  /** The bold value at the right. */
  value: ReactNode;
};

/**
 * Label and value rows with a hairline under each. `ruledLast` also draws the line under the last row, as the boards do when
 * another group of rows follows (the payout card's two lists). Not a description list: the boards' rows can carry a badge
 * beside the label, which a term cannot hold.
 */
export function PairRows({
  rows,
  ruledLast = false,
}: {
  rows: readonly PairRow[];
  ruledLast?: boolean;
}) {
  return (
    <div style={LIST}>
      {rows.map((row, index) => (
        <HairlineRow
          key={row.id}
          surface="admin"
          ruled={ruledLast || index < rows.length - 1}
        >
          <span style={LABEL}>{row.label}</span>
          <span style={VALUE}>{row.value}</span>
        </HairlineRow>
      ))}
    </div>
  );
}

const BLOCK: CSSProperties = { display: "block" };
const STRONG: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const MUTED_LINE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

/** A bold first line and a muted second line (a business and its area, a part and its note). */
export function TwoLines({
  first,
  second,
}: {
  first: ReactNode;
  second?: ReactNode;
}) {
  return (
    <span style={BLOCK}>
      <span style={STRONG}>{first}</span>
      {second === undefined || second === "" ? null : (
        <span style={MUTED_LINE}>{second}</span>
      )}
    </span>
  );
}

const PERSON: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  textDecoration: "none",
  color: "inherit",
};

const CONTENTS: CSSProperties = { display: "contents" };

/** The picture and the two lines of a person in a table: initials in a rounded square, the name over the area. */
export function PersonCell({
  name,
  area,
  href,
  onOpen,
  tone = "person",
}: {
  name: string;
  area: string;
  href: string;
  onOpen?: () => void;
  tone?: "person" | "neutral";
}) {
  return (
    <a
      href={href}
      style={PERSON}
      onClick={(event) => {
        if (!onOpen || !isPlainLeftClick(event)) return;
        event.preventDefault();
        onOpen();
      }}
    >
      {/* The name beside it says who this is; the letters would be read as well. */}
      <span aria-hidden="true" style={CONTENTS}>
        <Avatar
          initials={initials(name)}
          size={36}
          shape="square"
          tone={tone}
        />
      </span>
      <TwoLines first={name} second={area} />
    </a>
  );
}

const PAGER: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const PAGER_BUTTONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};

/** Where a page of a long list stands, as the server reports it (a cursor list: no page numbers). */
export type PagerPage = {
  from: number;
  to: number;
  total: number;
  hasPrevious: boolean;
  hasNext: boolean;
};

/** "1 to 3 of 6" with Previous and Next. Which page comes next is the caller's (it holds the cursors). */
export function Pager({
  page,
  onPage,
}: {
  page: PagerPage;
  onPage?: (direction: "previous" | "next") => void;
}) {
  return (
    <div style={PAGER}>
      <span>
        {t("p5.entrepreneurs.pager.range", {
          from: page.from,
          to: page.to,
          total: page.total,
        })}
      </span>
      <div style={PAGER_BUTTONS}>
        <Button
          size="admin-34"
          variant="secondary"
          disabled={!page.hasPrevious}
          onClick={() => onPage?.("previous")}
        >
          {t("p5.entrepreneurs.pager.previous")}
        </Button>
        <Button
          size="admin-34"
          variant="secondary"
          disabled={!page.hasNext}
          onClick={() => onPage?.("next")}
        >
          {t("p5.entrepreneurs.pager.next")}
        </Button>
      </div>
    </div>
  );
}
