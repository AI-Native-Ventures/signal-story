import { t } from "@signal-story/i18n";
import type { ReactNode } from "react";
import { Icon, type IconName } from "../icons/Icon.tsx";

export type NoticeTone = "danger" | "attention" | "success" | "info" | "dark";

type NoticeBase = {
  /** Stack: children one under the other. Row: text on the left, actions on the right. */
  layout?: "stack" | "row";
  /** A bold first line in the tone's colour, with an icon for danger and success. */
  title?: string;
  children: ReactNode;
};

/**
 * danger: red band, announced at once. attention: accent tint. success: green tint. info: blue tint.
 * dark: the unsaved-changes bar. The meaning is also in text: a hidden lead-in word per tone.
 * Only the looks the boards draw exist: admin has danger, attention and the dark bar; phone has the four tones.
 */
export type NoticeProps = NoticeBase &
  (
    | { surface: "admin"; tone: "danger" | "attention" | "dark" }
    | { surface: "phone"; tone: "danger" | "attention" | "success" | "info" }
  );

const ICON: Partial<Record<NoticeTone, { name: IconName; size: number; stroke?: number }>> = {
  danger: { name: "alert-triangle", size: 22 },
  success: { name: "check", size: 20, stroke: 2.5 },
};

/** A coloured band that tells the person something about the page, or about a change they have not saved. */
export function Notice({ tone, surface, layout = "stack", title, children }: NoticeProps) {
  const icon = ICON[tone];
  return (
    <div
      className="ss-notice"
      data-tone={tone}
      data-surface={surface}
      data-layout={layout}
      // Danger interrupts (the person must act); the rest wait for a pause in the reading.
      role={tone === "danger" ? "alert" : "status"}
    >
      <span className="ss-notice__lead">{t(`surfaces.notice.lead.${tone}`)}</span>
      {title !== undefined ? (
        <div className="ss-notice__title">
          {icon ? <Icon name={icon.name} size={icon.size} strokeWidth={icon.stroke} /> : null}
          <span>{title}</span>
        </div>
      ) : null}
      {children}
    </div>
  );
}
