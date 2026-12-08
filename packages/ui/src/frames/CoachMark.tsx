import { t } from "@signal-story/i18n";
import { type HTMLAttributes, type ReactNode, type Ref, useId } from "react";
import { createPortal } from "react-dom";
import { Button } from "../buttons/Button.tsx";
import { useModalLayer } from "../surfaces/Modal.tsx";

export type CoachMarkCardProps = {
  /** Which step this is, counting from 1, and how many there are. */
  step: number;
  total: number;
  title: string;
  /** Id of the title, so the dialog can point at it with `aria-labelledby`. */
  titleId?: string;
  onSkip: () => void;
  onNext: () => void;
  ref?: Ref<HTMLElement>;
  /** The words of the step. */
  children: ReactNode;
} & Omit<HTMLAttributes<HTMLElement>, "title" | "children">;

/**
 * The card of a coach mark and nothing else: the arrow that points at the thing being explained, the step count,
 * a title, the words, and Skip and Next. No overlay and no focus handling: `CoachMark` wraps it, the gallery draws
 * it alone to compare with the board. The last step says Done instead of Next.
 */
export function CoachMarkCard({ step, total, title, titleId, onSkip, onNext, ref, children, ...rest }: CoachMarkCardProps) {
  const stepId = useId();
  const textId = useId();
  return (
    <section
      ref={ref}
      className="ss-coach"
      aria-labelledby={titleId}
      // The name is the title; the description is the step count and the words, read when the card opens.
      aria-describedby={`${stepId} ${textId}`}
      {...rest}
    >
      <span className="ss-coach__arrow" aria-hidden="true" />
      {/* One polite live region around what changes from step to step, so Next is heard, not silent. */}
      <div className="ss-coach__content" aria-live="polite" aria-atomic="true">
        <span id={stepId} className="ss-coach__step">
          {t("frames.coach.step", { n: step, total })}
        </span>
        <h2 id={titleId} className="ss-coach__title">
          {title}
        </h2>
        <span id={textId} className="ss-coach__text">
          {children}
        </span>
      </div>
      <div className="ss-coach__actions">
        <span className="ss-coach__action">
          <Button size="phone-44" variant="secondary" fullWidth onClick={onSkip}>
            {t("frames.coach.skip")}
          </Button>
        </span>
        <span className="ss-coach__action">
          <Button size="phone-56" variant="primary" fullWidth onClick={onNext}>
            {step >= total ? t("frames.coach.done") : t("frames.coach.next")}
          </Button>
        </span>
      </div>
    </section>
  );
}

export type CoachMarkProps = Omit<CoachMarkCardProps, "ref" | "titleId" | "onSkip"> & {
  open: boolean;
  /** Called on Skip and on Escape. */
  onSkip: () => void;
  /** Where the dark cover starts, as a CSS length from the top edge (the thing being explained stays above it). */
  top?: string;
};

/**
 * A step of the first-use tour: a dark cover over the lower part of the phone with a card on it. It is a modal, on
 * the same stack as `Modal`: focus moves into the card, Escape skips the tour, Tab stays in the card, the page
 * behind is inert, and focus goes back to where it was when the card closes. A press on the cover does nothing, so a
 * stray tap does not end the tour.
 */
export function CoachMark({ open, onSkip, top, children, ...props }: CoachMarkProps) {
  const titleId = useId();
  const { layerRef, dialogRef } = useModalLayer(open, onSkip);
  if (!open) return null;
  return createPortal(
    <div
      ref={layerRef}
      className="ss-modal-layer ss-coach-layer"
      style={top === undefined ? undefined : { top }}
      onMouseDown={(event) => {
        // A press on the cover does nothing, and must not move focus to the body either (as Modal guards it).
        if (event.target === event.currentTarget) event.preventDefault();
      }}
    >
      <CoachMarkCard
        {...props}
        ref={dialogRef}
        titleId={titleId}
        onSkip={onSkip}
        role="dialog"
        aria-modal="true"
        tabIndex={-1}
      >
        {children}
      </CoachMarkCard>
    </div>,
    document.body,
  );
}
