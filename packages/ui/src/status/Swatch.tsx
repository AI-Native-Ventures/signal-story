import type { CSSProperties, ReactNode } from "react";

export type SwatchProps = {
  /** The colour's name, shown under the box ("Charcoal"). */
  name: string;
  /** The client's own colour, any CSS colour. Client data, not an interface colour. */
  color: string;
};

/** A client brand colour: a 56 high box with a hairline edge and its name under it (client/Brand). Not interactive. */
export function Swatch({ name, color }: SwatchProps) {
  return (
    <div className="ss-swatch">
      <div className="ss-swatch__box" style={{ "--swatch-color": color } as CSSProperties} />
      <span className="ss-swatch__name">{name}</span>
    </div>
  );
}

export type SwatchRowProps = {
  /** Names the group for screen readers, for example "My colours". */
  label: string;
  /** The swatches: `Swatch`es. */
  children: ReactNode;
};

/** Swatches side by side in four equal columns. */
export function SwatchRow({ label, children }: SwatchRowProps) {
  return (
    <div className="ss-swatch-row" role="group" aria-label={label}>
      {children}
    </div>
  );
}

export type LogoPreviewProps = {
  /** The wordmark, for example "KASI COALS". */
  name: string;
  /** The line under it, for example "SHISA NYAMA". */
  tagline: string;
  /** The client's own colours. Client data, not interface colours. */
  background: string;
  color: string;
  /** card: 140 high, on the brand page. option: 110 high, inside a logo choice. */
  size?: "card" | "option";
  /** How the client's wordmark is set: `default` 30 px, `spaced` 26 px with wide spacing, `large` 32 px with none. */
  lettering?: "default" | "spaced" | "large";
};

/** A client logo as it will look: the wordmark and a tagline, centred on the client's colour. */
export function LogoPreview({ name, tagline, background, color, size = "card", lettering = "default" }: LogoPreviewProps) {
  return (
    <span
      className="ss-logo-preview"
      data-size={size}
      data-lettering={lettering}
      style={{ "--logo-background": background, "--logo-color": color } as CSSProperties}
    >
      <span className="ss-logo-preview__name">{name}</span>
      <span className="ss-logo-preview__tagline">{tagline}</span>
    </span>
  );
}
