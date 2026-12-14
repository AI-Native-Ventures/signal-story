import { t } from "@signal-story/i18n";
import { Button, Modal, ModalSurface, StepMarker } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { BriefScreen } from "./Brief.tsx";
import type { HelpSheetVm, HelpTopicVm } from "./HelpSheet.vm.ts";

// The help sheet is the library's phone Modal. Its content (the numbered steps and the guide button) is the same in the
// two places it is drawn: live, in the Modal over whatever screen asked for help, and in the board, where the sheet sits on
// the scrim over the call brief inside the screen itself (a Modal is a layer on the page, which a board picture cannot hold).
const STEPS: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const STEP: CSSProperties = {
  display: "flex",
  alignItems: "flex-start",
  gap: "var(--ss-space-14)",
};
const STEP_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  lineHeight: "var(--ss-type-phone-strong-line-height)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const STEP_LINE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
const GUIDE: CSSProperties = { display: "flex" };
const ROOT: CSSProperties = { position: "relative" };
const SCRIM: CSSProperties = {
  position: "absolute",
  inset: 0,
  display: "flex",
  flexDirection: "column",
  justifyContent: "flex-end",
  background: "var(--ss-color-scrim-phone)",
};

type SheetActions = {
  /** Close was tapped (or Escape, or a press on the scrim). */
  onClose: () => void;
  /** The guide button calls this with its address on a click. Without it the button is a plain link. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
};

function SheetContent({
  topic,
  onNavigate,
}: {
  topic: HelpTopicVm;
  onNavigate: SheetActions["onNavigate"];
}) {
  return (
    <>
      <ol style={STEPS}>
        {topic.steps.map((step, index) => (
          <li key={step.id} style={STEP}>
            <StepMarker state="plain" n={index + 1} surface="phone" />
            <span style={STEP_TEXT}>
              <span style={STEP_TITLE}>{step.title}</span>
              <span style={STEP_LINE}>{step.text}</span>
            </span>
          </li>
        ))}
      </ol>
      <div style={GUIDE}>
        <Button
          size="phone-44"
          variant="secondary"
          fullWidth
          href={topic.guideHref}
          onClick={(event) => onNavigate?.(topic.guideHref, event)}
        >
          {t("entrepreneur.help-sheet.openGuide")}
        </Button>
      </div>
    </>
  );
}

export type HelpSheetProps = SheetActions & {
  /** The guide topic of the screen the person is on. */
  topic: HelpTopicVm;
  open: boolean;
};

/**
 * The help sheet, live: the library's phone Modal over the current screen, with the guide topic of that screen. Focus
 * moves into it, Escape and the scrim close it, and the page behind is inert while it is open (the Modal does all that).
 */
export function HelpSheet({
  topic,
  open,
  onClose,
  onNavigate,
}: HelpSheetProps) {
  return (
    <Modal surface="phone" open={open} onClose={onClose} title={topic.title}>
      <SheetContent topic={topic} onNavigate={onNavigate} />
    </Modal>
  );
}

export type HelpSheetScreenProps = {
  vm: HelpSheetVm;
  /** Close was tapped. The sheet always draws its Close control, with or without a handler. */
  onClose?: () => void;
  onNavigate?: SheetActions["onNavigate"];
};

const NOT_OPEN_HERE = () => {};

/** entrepreneur/HelpSheet: the call brief with the help sheet open over it, on the scrim. */
export function HelpSheetScreen({
  vm,
  onClose = NOT_OPEN_HERE,
  onNavigate,
}: HelpSheetScreenProps) {
  return (
    <div style={ROOT}>
      <BriefScreen vm={vm.brief} />
      <div style={SCRIM}>
        <ModalSurface
          surface="phone"
          title={vm.help.title}
          onClose={onClose}
          role="dialog"
          aria-modal="true"
        >
          <SheetContent topic={vm.help} onNavigate={onNavigate} />
        </ModalSurface>
      </div>
    </div>
  );
}
