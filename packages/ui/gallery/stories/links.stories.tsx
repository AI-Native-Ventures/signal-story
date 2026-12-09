import type { MouseEvent, ReactElement } from "react";
import { Button } from "../../src/buttons/Button.tsx";
import { CardLink } from "../../src/buttons/CardLink.tsx";
import { IconButton } from "../../src/buttons/IconButton.tsx";
import { RowLink } from "../../src/buttons/RowLink.tsx";
import { TextLink } from "../../src/buttons/TextLink.tsx";
import { isPlainLeftClick } from "../../src/buttons/link.ts";
import { MonthTile } from "../../src/choices/MonthTile.tsx";
import { ListRow } from "../../src/lists/ListRow.tsx";
import { NavItem } from "../../src/shells/NavItem.tsx";
import { SubNavItem } from "../../src/shells/SubNav.tsx";
import { TabBarItem } from "../../src/shells/TabBar.tsx";
import { Tab } from "../../src/shells/UnderlineTabs.tsx";
import type { Story } from "../types.ts";

// One story for each place the library draws a link that can be disabled (the 11 sites that share `linkProps`). Each holds
// an enabled link and a disabled one with a click counter, so test/links.spec.ts can check that the disabled link is
// focusable, announced as a disabled link and inert, and that a modified click on the enabled one is left to the browser.
// No board ref: these are for the interaction tests only.

declare global {
  interface Window {
    /** Click counts of the links stories, by `<site>:enabled` or `<site>:disabled`. Read by test/links.spec.ts. */
    __ssLinkClicks?: Record<string, number>;
  }
}

type Draw = (args: { disabled: boolean; label: string; onClick: (event: MouseEvent<HTMLElement>) => void }) => ReactElement;

type Site = { id: string; surface: "admin" | "phone"; draw: Draw };

/**
 * A router handler as a real screen writes it: it stops the hash change (the gallery reloads on one) for a plain left
 * click and leaves a modified click alone, as `isPlainLeftClick` is for.
 */
function handler(key: string) {
  return (event: MouseEvent<HTMLElement>) => {
    if (isPlainLeftClick(event)) event.preventDefault();
    window.__ssLinkClicks = { ...window.__ssLinkClicks, [key]: (window.__ssLinkClicks?.[key] ?? 0) + 1 };
  };
}

const SITES: Site[] = [
  {
    id: "button",
    surface: "admin",
    draw: ({ disabled, label, onClick }) => (
      <Button size="admin-34" variant="secondary" href="#button" disabled={disabled} onClick={onClick}>
        {label}
      </Button>
    ),
  },
  {
    id: "icon-button",
    surface: "phone",
    draw: ({ disabled, label, onClick }) => (
      <IconButton icon="chevron-left" size="plain" href="#icon-button" label={label} disabled={disabled} onClick={onClick} />
    ),
  },
  {
    id: "text-link",
    surface: "admin",
    draw: ({ disabled, label, onClick }) => (
      <TextLink href="#text-link" disabled={disabled} onClick={onClick}>
        {label}
      </TextLink>
    ),
  },
  {
    id: "row-link",
    surface: "phone",
    draw: ({ disabled, label, onClick }) => (
      <RowLink href="#row-link" tone="site" disabled={disabled} onClick={onClick}>
        {label}
      </RowLink>
    ),
  },
  {
    id: "card-link",
    surface: "phone",
    draw: ({ disabled, label, onClick }) => (
      <CardLink href="#card-link" surface="phone" disabled={disabled} onClick={onClick}>
        <span>{label}</span>
      </CardLink>
    ),
  },
  {
    id: "list-row",
    surface: "phone",
    draw: ({ disabled, label, onClick }) => (
      <ListRow href="#list-row" icon="file-text" disabled={disabled} onClick={onClick}>
        {label}
      </ListRow>
    ),
  },
  {
    id: "nav-item",
    surface: "admin",
    draw: ({ disabled, label, onClick }) => (
      <NavItem icon="home" href="#nav-item" disabled={disabled} ariaLabel={`${label}, 5`} onClick={onClick}>
        {label}
      </NavItem>
    ),
  },
  {
    id: "sub-nav-item",
    surface: "admin",
    draw: ({ disabled, label, onClick }) => (
      <SubNavItem href="#sub-nav-item" disabled={disabled} onClick={onClick}>
        {label}
      </SubNavItem>
    ),
  },
  {
    id: "tab-bar-item",
    surface: "phone",
    draw: ({ disabled, label, onClick }) => (
      <TabBarItem icon="home" href="#tab-bar-item" disabled={disabled} onClick={onClick}>
        {label}
      </TabBarItem>
    ),
  },
  {
    id: "tab",
    surface: "admin",
    draw: ({ disabled, label, onClick }) => (
      <Tab href="#tab" disabled={disabled} onClick={onClick}>
        {label}
      </Tab>
    ),
  },
  {
    id: "month-tile",
    surface: "phone",
    draw: ({ disabled, label, onClick }) => (
      <MonthTile label={label} name={label} href="#month-tile" unavailable={disabled} onClick={onClick} />
    ),
  },
];

export const stories: Story[] = SITES.map((site) => {
  const id = `links-live-${site.id}`;
  return {
    id,
    surface: site.surface,
    width: 320,
    background: "#FFFFFF",
    render: () => (
      <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 12, padding: 8 }}>
        {site.draw({ disabled: false, label: `Open ${site.id}`, onClick: handler(`${site.id}:enabled`) })}
        {site.draw({ disabled: true, label: `Dimmed ${site.id}`, onClick: handler(`${site.id}:disabled`) })}
      </div>
    ),
  };
});
