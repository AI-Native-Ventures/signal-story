import type { ReactNode } from "react";

export type PageTitleProps = {
  /** admin: 28 over 34. phone: 26 over 32. Both bold with -0.01em tracking. */
  surface: "admin" | "phone";
  id?: string;
  children: ReactNode;
};

/** The one `h1` of a screen. Real heading semantics: a page has exactly one. */
export function PageTitle({ surface, id, children }: PageTitleProps) {
  return (
    <h1 className="ss-page-title" data-surface={surface} id={id}>
      {children}
    </h1>
  );
}
