import { Avatar } from "@signal-story/ui";
import type { CSSProperties } from "react";

// Pieces the Entrepreneurs screens share (Trial calls, Commission, Payouts): the person cell of a table or card head. Arrangements only; every look comes from the library or from tokens.

const PERSON: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const SUB: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

/** A square 36 avatar with the person's name, and a muted line under it when there is one ("Katlehong"). */
export function PersonCell({
  initials,
  name,
  sub,
}: {
  initials: string;
  name: string;
  sub?: string;
}) {
  return (
    <span style={PERSON}>
      <Avatar initials={initials} size={36} shape="square" />
      <span>
        <span style={NAME}>{name}</span>
        {sub !== undefined ? <span style={SUB}>{sub}</span> : null}
      </span>
    </span>
  );
}
