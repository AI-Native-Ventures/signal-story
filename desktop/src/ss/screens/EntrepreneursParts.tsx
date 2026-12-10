import { t } from "@signal-story/i18n";
import {
  Avatar,
  type AvatarSize,
  Button,
  HairlineRow,
  isPlainLeftClick,
  PageTitle,
} from "@signal-story/ui";
import {
  Children,
  type CSSProperties,
  Fragment,
  isValidElement,
  type ReactNode,
} from "react";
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

/**
 * The picture and the two lines of a person in a table: initials in a rounded square, the name over the area. With an `href`
 * the whole cell is a link (a plain click goes to `onOpen` when there is one); without one it is plain text, so no link goes
 * nowhere. The area is optional: without it the name stands alone.
 */
export function PersonCell({
  name,
  area,
  href,
  onOpen,
  tone = "person",
  size = 36,
}: {
  name: string;
  area?: string;
  href?: string;
  onOpen?: () => void;
  tone?: "person" | "neutral";
  size?: AvatarSize;
}) {
  const inside = (
    <>
      {/* The name beside it says who this is; the letters would be read as well. */}
      <span aria-hidden="true" style={CONTENTS}>
        <Avatar
          initials={initials(name)}
          size={size}
          shape="square"
          tone={tone}
        />
      </span>
      <TwoLines first={name} second={area} />
    </>
  );
  if (href === undefined) return <span style={PERSON}>{inside}</span>;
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
      {inside}
    </a>
  );
}

const TILE_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const TILE_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 200px",
  minWidth: 0,
};

/** The children in order, with a fragment's children in its place and empty children dropped. */
function flatten(children: ReactNode): ReactNode[] {
  return Children.toArray(children).flatMap((child) =>
    isValidElement<{ children?: ReactNode }>(child) && child.type === Fragment
      ? flatten(child.props.children)
      : [child],
  );
}

/** A row of figures that wraps. Each child (a `StatTile`) gets a slot of equal share, 200 at least, that the tile fills. */
export function TileRow({ children }: { children?: ReactNode }) {
  return (
    <div style={TILE_ROW}>
      {flatten(children).map((child, index) => (
        // The tiles are a fixed list in a fixed order; a slot has no identity of its own.
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
        <div key={index} style={TILE_SLOT}>
          {child}
        </div>
      ))}
    </div>
  );
}

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const WHO: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const NAME: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
};
const HEAD_ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "var(--ss-space-10)",
};

/**
 * The title of a page about one person: their picture and name, a badge beside it, and the page's actions at the right.
 * Used by one entrepreneur (36 picture) and one application (52 picture).
 */
export function PersonHeader({
  name,
  size,
  tone = "person",
  badge,
  actions,
}: {
  name: string;
  size: AvatarSize;
  tone?: "person" | "neutral" | "info";
  /** The state badge beside the name. */
  badge?: ReactNode;
  /** The buttons at the right. */
  actions?: ReactNode;
}) {
  return (
    <div style={HEAD}>
      <div style={WHO}>
        <PageTitle surface="admin">
          <span style={NAME}>
            <span aria-hidden="true" style={CONTENTS}>
              <Avatar
                initials={initials(name)}
                size={size}
                shape="square"
                tone={tone}
              />
            </span>
            {name}
          </span>
        </PageTitle>
        {badge}
      </div>
      <div style={HEAD_ACTIONS}>{actions}</div>
    </div>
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
