// Story content for the surfaces family: the text, rows and small pieces that sit inside a card, lane, panel,
// notice or modal on the boards. Copied from the board elements (colours and sizes are the boards' own).
// Not a story file (no ".stories." in the name), so the gallery and the visual spec skip it.
import type { CSSProperties, ReactNode } from "react";
import { Icon } from "../../src/icons/Icon.tsx";

const INK = "#0B0B0E";
const MUTED = "#4B4B54";
const FAINT = "#C9C9D1";

/** The three-bar logo mark with the word, as the sign-in card and the earnings card draw it. */
export function LogoWord() {
  return (
    <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
      <svg aria-hidden="true" viewBox="0 0 309 372" width="18" height="22" style={{ flex: "none" }}>
        <rect x="0" y="31" width="85" height="309" rx="42.5" fill="#F27B35" />
        <rect x="112" y="0" width="85" height="372" rx="42.5" fill="#29ABE2" />
        <rect x="224" y="31" width="85" height="309" rx="42.5" fill="#7AC943" />
      </svg>
      <span style={{ fontFamily: "'Poppins', sans-serif", fontWeight: 600, fontSize: 17 }}>Signal Story</span>
    </span>
  );
}

/** A quick-action row: a quiet outlined link with a chevron (admin/Main "Quick actions"). */
export function QuickRow({ children }: { children: string }) {
  return (
    <a
      href="#next"
      style={{
        display: "flex",
        alignItems: "center",
        justifyContent: "space-between",
        height: 36,
        padding: "0 14px",
        borderRadius: 9,
        border: "1.5px solid #E2E2E7",
        fontSize: 13,
        fontWeight: 700,
        color: INK,
        textDecoration: "none",
      }}
    >
      {children}
      <span style={{ display: "flex", color: MUTED }}>
        <Icon name="chevron-right" size={18} />
      </span>
    </a>
  );
}

/** The progress track on a stat tile (a plain bar; the status family owns the real ProgressBar). */
export function Bar({ percent, track, label }: { percent: string; track: string; label: string }) {
  return (
    <div role="img" aria-label={label} style={{ height: 8, borderRadius: 4, background: track }}>
      <div style={{ width: percent, height: 8, borderRadius: 4, background: "#FF6709" }} />
    </div>
  );
}

/** One figure of the dark day card: a number over a small caption. */
export function DayFigure({ value, caption }: { value: string; caption: string }) {
  return (
    <div style={{ display: "flex", flexDirection: "column" }}>
      <span
        style={{
          fontSize: "var(--ss-type-day-figure-size)",
          lineHeight: "var(--ss-type-day-figure-line-height)",
          fontWeight: "var(--ss-type-day-figure-weight)",
        }}
      >
        {value}
      </span>
      <span style={{ fontSize: 13, color: FAINT }}>{caption}</span>
    </div>
  );
}

/** A text field as the admin modals draw it: bold label over a 44 high box. */
export function ModalField({ id, label, value, optional }: { id: string; label: string; value?: string; optional?: boolean }) {
  return (
    <div style={{ flex: "1 1 240px", minWidth: 0, display: "flex", flexDirection: "column", gap: 6 }}>
      <label htmlFor={id} style={{ fontSize: 14, fontWeight: 700 }}>
        {label}
        {optional ? (
          <>
            {" "}
            <span style={{ fontWeight: 500, color: MUTED }}>Optional</span>
          </>
        ) : null}
      </label>
      <input
        id={id}
        type="text"
        defaultValue={value}
        readOnly
        style={{
          boxSizing: "border-box",
          width: "100%",
          height: 44,
          borderRadius: 10,
          border: "1px solid #8A8A94",
          padding: "0 12px",
          font: "500 15px 'DM Sans', sans-serif",
          color: INK,
        }}
      />
    </div>
  );
}

/** A label and its value, side by side, as the confirm panels on the client portal draw them. */
export function SummaryRow({ label, value, bold }: { label: string; value: string; bold?: boolean }) {
  return (
    <div style={{ display: "flex", justifyContent: "space-between", gap: 12, fontSize: 16, lineHeight: "24px" }}>
      <span style={{ color: MUTED }}>{label}</span>
      <span style={{ fontWeight: bold ? 700 : 600, textAlign: "right" }}>{value}</span>
    </div>
  );
}

/** A numbered step of the help sheet. */
export function SheetStep({ n, title, text }: { n: number; title: string; text: string }) {
  return (
    <li style={{ display: "flex", gap: 14, alignItems: "flex-start" }}>
      <span
        style={{
          flex: "none",
          width: 32,
          height: 32,
          borderRadius: 16,
          background: INK,
          color: "#FFFFFF",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          fontWeight: 700,
          fontSize: 15,
        }}
      >
        {n}
      </span>
      <span style={{ flex: 1, display: "flex", flexDirection: "column", gap: 4 }}>
        <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 700 }}>{title}</span>
        <span style={{ fontSize: 15, lineHeight: "22px", color: MUTED }}>{text}</span>
      </span>
    </li>
  );
}

export const sheetList: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: 16,
};

/** The earnings card content (entrepreneur/Earn): logo and role, the amount, then name and pay-out date. */
export function EarningsContent() {
  const label: CSSProperties = { fontSize: 11, fontWeight: 700, letterSpacing: "0.08em", color: FAINT };
  return (
    <>
      <div style={{ position: "relative", display: "flex", alignItems: "center", justifyContent: "space-between" }}>
        <LogoWord />
        <span style={{ fontSize: 12, fontWeight: 700, letterSpacing: "0.08em", color: FAINT }}>ENTREPRENEUR</span>
      </div>
      <div style={{ position: "relative", display: "flex", flexDirection: "column", gap: 2 }}>
        <span style={{ fontSize: 13, fontWeight: 600, color: FAINT }}>Earned in December</span>
        <span style={{ fontSize: 42, lineHeight: "46px", fontWeight: 700, letterSpacing: "-0.01em", whiteSpace: "nowrap" }}>R1,000</span>
      </div>
      <div style={{ position: "relative", display: "flex", alignItems: "flex-end", justifyContent: "space-between", gap: 12 }}>
        <span style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column" }}>
          <span style={label}>NAME</span>
          <span
            style={{
              fontSize: 15,
              fontWeight: 700,
              letterSpacing: "0.04em",
              whiteSpace: "nowrap",
              overflow: "hidden",
              textOverflow: "ellipsis",
            }}
          >
            THABO MOKOENA
          </span>
        </span>
        <span style={{ flex: "none", display: "flex", flexDirection: "column", alignItems: "flex-end" }}>
          <span style={{ ...label, whiteSpace: "nowrap" }}>PAYS OUT</span>
          <span style={{ fontSize: 15, fontWeight: 700, whiteSpace: "nowrap" }}>31 DEC</span>
        </span>
      </div>
    </>
  );
}

/** Body text of a phone notice: 15/22. */
export function NoticeText({ children }: { children: ReactNode }) {
  return <span style={{ fontSize: 15, lineHeight: "22px" }}>{children}</span>;
}
