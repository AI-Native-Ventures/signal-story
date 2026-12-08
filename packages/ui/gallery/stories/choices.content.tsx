import type { ReactNode } from "react";
import { Icon } from "../../src/icons/Icon.tsx";
import { RadioMark } from "../../src/choices/Radio.tsx";

// Story content for choice cards: what a screen puts inside the card. Copied from the boards (client/Cancel and
// client/Plans), so the card can be compared pixel for pixel. Not part of the library.

/** The price at the right of a row card ("R5,000"). */
export function PriceTag({ children }: { children: ReactNode }) {
  return (
    <span
      style={{
        flex: "none",
        fontSize: "var(--ss-type-phone-strong-size)",
        fontWeight: "var(--ss-type-phone-strong-weight)",
        color: "var(--ss-color-ink)",
      }}
    >
      {children}
    </span>
  );
}

/** A pricing plan inside a compact card: mark, name, price, then a list of what is in it. */
export function PlanBody({
  selected,
  title,
  price,
  lines,
}: {
  selected: boolean;
  title: string;
  price: string;
  lines: string[];
}) {
  return (
    <>
      <span style={{ display: "flex", gap: "var(--ss-space-12)", alignItems: "flex-start" }}>
        <span style={{ flex: "none", marginTop: "var(--ss-space-2)", display: "flex" }}>
          <RadioMark checked={selected} />
        </span>
        <span
          style={{
            flex: 1,
            fontSize: "var(--ss-type-phone-strong-size)",
            lineHeight: "var(--ss-type-phone-strong-line-height)",
            fontWeight: "var(--ss-type-phone-strong-weight)",
          }}
        >
          {title}
        </span>
        <span style={{ flex: "none", textAlign: "right" }}>
          <span
            style={{
              display: "block",
              fontSize: "var(--ss-type-stat-sm-size)",
              lineHeight: "var(--ss-type-stat-sm-line-height)",
              fontWeight: "var(--ss-type-stat-sm-weight)",
            }}
          >
            {price}
          </span>
          <span
            style={{
              display: "block",
              fontSize: "var(--ss-type-admin-caption-lh-size)",
              lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
              color: "var(--ss-color-muted)",
            }}
          >
            a month
          </span>
        </span>
      </span>
      <ul
        style={{
          margin: 0,
          padding: 0,
          listStyle: "none",
          display: "flex",
          flexDirection: "column",
          gap: "var(--ss-space-4)",
        }}
      >
        {lines.map((line) => (
          <li
            key={line}
            style={{
              display: "flex",
              gap: "var(--ss-space-8)",
              alignItems: "flex-start",
              fontSize: "var(--ss-type-phone-body-sm-size)",
              lineHeight: "1.375rem",
              color: "var(--ss-color-ink)",
            }}
          >
            <span style={{ flex: "none", display: "flex", color: "var(--ss-color-success)" }}>
              <Icon name="check" size={18} />
            </span>
            <span style={{ flex: 1 }}>{line}</span>
          </li>
        ))}
      </ul>
    </>
  );
}
