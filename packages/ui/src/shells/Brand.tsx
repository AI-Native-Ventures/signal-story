import { t } from "@signal-story/i18n";

export type BrandProps = {
  /** Draw "Signal Story" next to the mark. Off on the phone bars that only have room for the mark. Default on. */
  wordmark?: boolean;
};

const BARS = (
  <>
    <rect className="ss-brand__bar ss-brand__bar--orange" x="0" y="31" width="85" height="309" rx="42.5" />
    <rect className="ss-brand__bar ss-brand__bar--blue" x="112" y="0" width="85" height="372" rx="42.5" />
    <rect className="ss-brand__bar ss-brand__bar--green" x="224" y="31" width="85" height="309" rx="42.5" />
  </>
);

/**
 * The logo: three rounded bars and the name in the logo face. Not a link, as on the boards.
 * Without the wordmark the mark carries the name for screen readers.
 */
export function Brand({ wordmark = true }: BrandProps) {
  const name = t("shells.brand.name");
  return (
    <div className="ss-brand">
      {wordmark ? (
        <svg className="ss-brand__mark" viewBox="0 0 309 372" aria-hidden="true" focusable="false">
          {BARS}
        </svg>
      ) : (
        <svg className="ss-brand__mark" viewBox="0 0 309 372" role="img" aria-label={name}>
          <title>{name}</title>
          {BARS}
        </svg>
      )}
      {wordmark ? <span className="ss-brand__name">{name}</span> : null}
    </div>
  );
}
