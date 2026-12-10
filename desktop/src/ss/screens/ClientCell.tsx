import { Avatar } from "@signal-story/ui";
import type { CSSProperties } from "react";

// A client in a table cell: a rounded square with two letters, then the name in bold. Used by the posting queue, Leaving and
// Credits.

const CELL: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};

export function ClientCell({
  name,
  initials,
}: {
  name: string;
  initials: string;
}) {
  return (
    <span style={CELL}>
      <Avatar initials={initials} size={36} shape="square" />
      <b>{name}</b>
    </span>
  );
}
