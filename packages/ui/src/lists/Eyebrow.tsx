import type { ReactNode } from "react";

export type EyebrowProps = {
  /** `span` for a line over a heading, `h2` when it is the heading of a section (a list's name). Defaults to span. */
  as?: "span" | "h2";
  id?: string;
  children: ReactNode;
};

/** A small muted line in capitals: the word over a card's question, the name of a group of cards, a "while waiting" label. */
export function Eyebrow({ as: Tag = "span", id, children }: EyebrowProps) {
  return (
    <Tag className="ss-eyebrow" id={id}>
      {children}
    </Tag>
  );
}
