import { CheckBadge } from "../status/CheckBadge.tsx";
import { HairlineRow } from "./HairlineRow.tsx";

export type CheckItem = {
  id: string;
  label: string;
  /** A line under the label. */
  detail?: string;
};

export type CheckListProps = {
  items: readonly CheckItem[];
  /**
   * The ticks only decorate the rows (a list of rules that always hold) and are hidden from screen readers. Without it each
   * tick is read as "Done": the list is a list of checks that passed.
   */
  decorativeMarks?: boolean;
};

/** Checks in words, each with a tick in a green circle and an optional line under it. Every item shown is a check that passed. */
export function CheckList({ items, decorativeMarks = false }: CheckListProps) {
  return (
    <ul className="ss-check-list">
      {items.map((item) => (
        <HairlineRow
          as="li"
          key={item.id}
          surface="admin"
          align="start"
          justify="start"
        >
          <span className="ss-check-list__mark">
            <CheckBadge size={22} decorative={decorativeMarks} />
          </span>
          <span className="ss-check-list__label">
            {item.label}
            {item.detail ? (
              <span className="ss-check-list__detail">{item.detail}</span>
            ) : null}
          </span>
        </HairlineRow>
      ))}
    </ul>
  );
}
