import { t } from "@signal-story/i18n";
import { type MouseEvent, type ReactNode, useId } from "react";
import { Button } from "../buttons/Button.tsx";
import { CardLink } from "../buttons/CardLink.tsx";
import { isPlainLeftClick } from "../buttons/link.ts";
import { Icon } from "../icons/Icon.tsx";
import { Badge, type BadgeTone } from "../status/Badge.tsx";

type MediaCardCommon = {
  /**
   * The picture in the 118 high header: an `img` the caller sizes (a photo with `object-fit: cover`, or a crop of a
   * sprite). The header clips it. Give the `img` `alt=""` when the title says what it shows.
   */
  photo: ReactNode;
  title: string;
  subtitle?: string;
};

export type MediaCardProps =
  | (MediaCardCommon & {
      /** The whole card is one link (the industries list). Put no other link or button inside it. */
      href: string;
      /** A small white badge laid over the top left of the picture ("Fits us now"). It sits before the title in the markup, as the board draws it, so it is read first. */
      badge?: { tone: BadgeTone; label: string };
      /** Gets the raw click. Call `preventDefault()` only when `isPlainLeftClick(event)`, so Cmd-click and Ctrl-click still open a new tab. */
      onClick?: (event: MouseEvent<HTMLElement>) => void;
    })
  | (MediaCardCommon & {
      href?: undefined;
      /** A small caps line above the title (the group the business type belongs to). */
      eyebrow?: string;
      /** Selected: a 2px accent border and a dark "Selected" button. Exposed as `aria-pressed` on the button. */
      selected: boolean;
      onSelect: () => void;
      /** Where "Details" goes. */
      detailsHref: string;
      /** Called for a plain left click on "Details" (a Cmd or Ctrl click is left to the browser). Call `preventDefault()` to stay on the page. */
      onDetails?: (event: MouseEvent<HTMLElement>) => void;
    });

/**
 * A photo header over a title and a subtitle. Two kinds: a link card (`href`, one tab stop, the picture and text are
 * the link) and a choice card (`selected`, `onSelect`, `detailsHref`: a group named by its title, with a real Select
 * toggle and a Details link inside).
 *
 * The link card is a `CardLink` (media look) so it shares its hover, focus and disabled looks. The Select toggle is
 * this card's own 32 high button: no `Button` size draws a 32 box with a pressed state.
 */
export function MediaCard(props: MediaCardProps) {
  const titleId = useId();
  if (props.href !== undefined) {
    const { badge } = props;
    return (
      <CardLink href={props.href} surface="admin" media onClick={props.onClick}>
        <span className="ss-media-card__photo">{props.photo}</span>
        {badge ? (
          <span className="ss-media-card__overlay">
            <Badge tone={badge.tone} size="small" onWhite>
              {badge.label}
            </Badge>
          </span>
        ) : null}
        <span className="ss-media-card__body" data-layout="link">
          <span className="ss-media-card__title" data-style="link">
            {props.title}
          </span>
          {props.subtitle !== undefined ? <span className="ss-media-card__subtitle">{props.subtitle}</span> : null}
        </span>
      </CardLink>
    );
  }
  const { eyebrow, selected, onSelect, detailsHref, onDetails } = props;
  return (
    <div className="ss-media-card" data-selected={selected ? "true" : undefined} role="group" aria-labelledby={titleId}>
      <div className="ss-media-card__photo">{props.photo}</div>
      <div className="ss-media-card__body" data-layout="choice">
        {eyebrow !== undefined ? <span className="ss-media-card__eyebrow">{eyebrow}</span> : null}
        <div className="ss-media-card__text">
          <span id={titleId} className="ss-media-card__title">
            {props.title}
          </span>
          {props.subtitle !== undefined ? <span className="ss-media-card__subtitle">{props.subtitle}</span> : null}
        </div>
        <div className="ss-media-card__actions">
          <button type="button" className="ss-media-card__select" aria-pressed={selected} aria-describedby={titleId} onClick={onSelect}>
            {selected ? <Icon name="check" size={16} strokeWidth={2.5} /> : null}
            {selected ? t("surfaces.media.selected") : t("surfaces.media.select")}
          </button>
          <Button size="admin-36" variant="quiet"
            href={detailsHref}
            onClick={onDetails && ((event) => isPlainLeftClick(event) && onDetails(event))}
          >
            {t("surfaces.media.details")}
          </Button>
        </div>
      </div>
    </div>
  );
}
