import type { ReactNode } from "react";
import { Icon } from "../icons/Icon.tsx";

export type TickListProps = {
  /** One line each. `id` is the React key, so a line keeps its place when the list changes. */
  items: readonly { id: string; text: ReactNode }[];
};

/**
 * The phone bullet list the client boards use for facts that hold (the terms, what a plan includes): a green tick,
 * then the line, 15 over 22, 4 apart. A real `ul`, so screen readers count the lines. The tick is decoration.
 */
export function TickList({ items }: TickListProps) {
  return (
    <ul className="ss-tick-list">
      {items.map((item) => (
        <li key={item.id} className="ss-tick-list__item">
          <span className="ss-tick-list__tick">
            <Icon name="check" size={18} />
          </span>
          <span className="ss-tick-list__text">{item.text}</span>
        </li>
      ))}
    </ul>
  );
}
