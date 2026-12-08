import type { ReactNode } from "react";

export type SectionTitleProps = {
  id?: string;
  children: ReactNode;
};

/** A card or section title: an `h2`, admin 18 over 24, bold. The phone portals draw no `h2`. */
export function SectionTitle({ id, children }: SectionTitleProps) {
  return (
    <h2 className="ss-section-title" id={id}>
      {children}
    </h2>
  );
}
