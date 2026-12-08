import { t } from "@signal-story/i18n";
import { Icon } from "../icons/Icon.tsx";
import { tokens } from "../tokens/tokens.ts";
import { CheckBadge } from "./CheckBadge.tsx";

/**
 * Where the marker is drawn. admin: 22 circles in setup lists. phone: 32 circles in journeys. wizard: 26 circles in the
 * admin "add a number" steps. guide: 28 rounded squares in the settings guide.
 */
export type StepMarkerSurface = "admin" | "phone" | "wizard" | "guide";
/** plain is a numbered item with no progress (the ink numbers in instruction lists). alert is the admin "!" marker. */
export type StepMarkerState = "done" | "current" | "todo" | "plain" | "alert";

export type StepMarkerProps = {
  state: StepMarkerState;
  /** The step number. Not shown for done (a tick) or alert ("!"). */
  n?: number;
  surface?: StepMarkerSurface;
  /** Name for the alert marker. Defaults to "Needs attention". */
  label?: string;
};

/** A numbered circle that says where a step stands. Done and alert carry a name, so colour is never the only signal. */
export function StepMarker({ state, n, surface = "phone", label }: StepMarkerProps) {
  if (state === "done" && (surface === "admin" || surface === "phone")) {
    return <CheckBadge size={surface === "admin" ? 22 : 28} />;
  }
  const alert = state === "alert";
  const done = state === "done";
  return (
    <span
      className="ss-step-marker"
      data-surface={surface}
      data-state={state}
      aria-current={state === "current" ? "step" : undefined}
      {...(alert ? { role: "img", "aria-label": label ?? t("status.needsAttention") } : {})}
      {...(done ? { role: "img", "aria-label": t("status.done") } : {})}
    >
      {done ? <Icon name="check" size={tokens.ladder["check-badge"]["22"].icon} /> : alert ? "!" : n}
    </span>
  );
}
