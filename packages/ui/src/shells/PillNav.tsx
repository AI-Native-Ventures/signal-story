import type { MouseEvent } from "react";
import { navigateClick } from "../buttons/link.ts";

export type PillLink = {
  id: string;
  label: string;
  href: string;
  /** A number after the label ("Approvals 16"). */
  count?: number;
};

export type PillNavProps = {
  /** The landmark's name, for example "Browser pages". */
  label: string;
  items: readonly PillLink[];
  /** The `id` of the page on screen. Gets `aria-current="page"` and the ink fill. */
  active: string;
  /** Called for a plain left click on a link; a Cmd, Ctrl or Shift click is left to the browser (a new tab). Call `preventDefault()` here to navigate without a page load. */
  onNavigate?: (id: string, event: MouseEvent<HTMLElement>) => void;
};

/**
 * A row of pills that are links to separate pages (the Browser pages). It is navigation, not a filter: each pill goes
 * to its own page and the one you are on is `aria-current="page"`, where a `FilterChip` is a toggle with `aria-pressed`.
 * The look is the filter chip's (36 high, radius 18), so the chip's class and tokens are reused, not copied.
 */
export function PillNav({ label, items, active, onNavigate }: PillNavProps) {
  return (
    <nav className="ss-pill-nav" aria-label={label}>
      <ul className="ss-pill-nav__list">
        {items.map((item) => (
          <li key={item.id}>
            <a
              className="ss-filter-chip ss-pill-nav__link"
              href={item.href}
              aria-current={item.id === active ? "page" : undefined}
              onClick={navigateClick(item.id, onNavigate)}
            >
              {item.label}
              {item.count !== undefined ? <span className="ss-filter-chip__count">{item.count}</span> : null}
            </a>
          </li>
        ))}
      </ul>
    </nav>
  );
}
