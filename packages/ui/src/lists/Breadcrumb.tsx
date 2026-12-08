import { t } from "@signal-story/i18n";
import { TextLink } from "../buttons/TextLink.tsx";

export type BreadcrumbItem = {
  label: string;
  /** Where it goes. Leave it out for the page on screen: it is then plain text with `aria-current="page"` and no separator after it. */
  href?: string;
};

export type BreadcrumbProps = {
  items: readonly BreadcrumbItem[];
  /** The name of the landmark. Defaults to "Breadcrumb". */
  label?: string;
};

/**
 * The trail above an admin page title ("Agents / Designer"): 14 bold muted links, each followed by a "/". The page
 * on screen is the last item without an `href`; when the page title sits right under the trail instead (the boards
 * with a heading), the trail is only links and each is followed by a "/".
 *
 * It lives in the lists family because it is an ordered list of links; each link is a `TextLink` (muted, taking the
 * trail's text size). The separators are hidden from screen readers: the list already says how many steps there are.
 */
export function Breadcrumb({ items, label }: BreadcrumbProps) {
  return (
    <nav className="ss-breadcrumb" aria-label={label ?? t("lists.breadcrumb.label")}>
      <ol className="ss-breadcrumb__list">
        {items.map((item) => (
          <li key={`${item.label}:${item.href ?? ""}`} className="ss-breadcrumb__item">
            {item.href !== undefined ? (
              <>
                <TextLink href={item.href} tone="muted" inheritText>
                  {item.label}
                </TextLink>
                <span aria-hidden="true">{t("lists.breadcrumb.separator")}</span>
              </>
            ) : (
              <span aria-current="page">{item.label}</span>
            )}
          </li>
        ))}
      </ol>
    </nav>
  );
}
