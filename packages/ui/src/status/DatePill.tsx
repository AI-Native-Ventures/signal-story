import type { ReactNode } from "react";

export type DatePillProps = {
  /** The day label, for example "Today". */
  children: ReactNode;
};

/** The white day label that sits centred between phone messages. */
export function DatePill({ children }: DatePillProps) {
  return <span className="ss-date-pill">{children}</span>;
}
