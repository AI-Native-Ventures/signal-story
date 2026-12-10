import type { ReactNode } from "react";
import { Eyebrow } from "./Eyebrow.tsx";
import { SectionTitle } from "./SectionTitle.tsx";

export type CardHeadProps = {
  /** The small line over the question. */
  eyebrow: string;
  /** The question: the card's heading (an `h2`). */
  children: ReactNode;
};

/** The two-line head of a card that asks something: an eyebrow over the question. */
export function CardHead({ eyebrow, children }: CardHeadProps) {
  return (
    <div className="ss-card-head">
      <Eyebrow>{eyebrow}</Eyebrow>
      <SectionTitle>{children}</SectionTitle>
    </div>
  );
}
