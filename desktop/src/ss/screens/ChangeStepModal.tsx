import { t } from "@signal-story/i18n";
import { Button, ChoicePill, Modal } from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import {
  COMMISSION_STEPS,
  type CommissionStep,
  SIGNAL_STORY,
  type StepChange,
} from "./Commission.vm.ts";

// "Change" on a Commission row: who holds each of the three steps of one client. No board draws it (canary only), so it is
// built from the library Modal and pick-one rows of ChoicePills. One Save change sends the steps whose holder changed, and only
// those, in one call: a step nobody touched keeps its holder (a row can be split). A change
// is a new entry in the ledger on the server, never an edit.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const ROWS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const STEP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
  margin: 0,
  padding: 0,
  border: 0,
  minWidth: 0,
};
const LABEL: CSSProperties = {
  padding: 0,
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};

export type ChangeStepModalProps = {
  open: boolean;
  onClose: () => void;
  /** The client the change is for. */
  row: {
    id: string;
    clientName: string;
    /** Who holds each step now: an entrepreneur's id, or `signal_story`. A row can be split, so each step has its own. */
    holders: Record<CommissionStep, string>;
    /** Names by id of the holders above who are not in the list below (left or paused). */
    holderNames?: Record<string, string>;
  };
  /** The entrepreneurs a step can go to; Signal Story is always offered as well. */
  holders: ReadonlyArray<{ id: string; name: string }>;
  /** Called once with the steps that changed holder, and only those. The dialog closes when it resolves and stays open, saying so, when it fails. */
  onSave?: (change: StepChange) => Promise<void> | void;
};

/** The Change dialog of the Commission table. */
export function ChangeStepModal({
  open,
  onClose,
  row,
  holders,
  onSave,
}: ChangeStepModalProps) {
  const [picked, setPicked] = useState(row.holders);
  const save = useGuardedAction(async (change: StepChange) => {
    await onSave?.(change);
    onClose();
  }, "Change who won a step");
  const options = [
    { id: SIGNAL_STORY, name: t("commission.change.signalStory") },
    ...holders,
  ];
  const changedSteps = COMMISSION_STEPS.filter(
    (step) => picked[step] !== row.holders[step],
  );
  const changed = changedSteps.length > 0;
  /** Only what changed: a step nobody touched keeps its holder, whoever that is. */
  const change = (): StepChange => ({
    rowId: row.id,
    holders: Object.fromEntries(
      changedSteps.map((step) => [step, picked[step]]),
    ),
  });
  return (
    <Modal
      open={open}
      onClose={onClose}
      surface="admin"
      eyebrow={row.clientName}
      title={t("commission.change.title")}
      footer={
        <>
          <Button
            size="admin-40"
            variant="secondary"
            disabled={save.pending}
            onClick={onClose}
          >
            {t("commission.change.cancel")}
          </Button>
          <Button
            size="admin-40"
            loading={save.pending}
            disabled={!changed}
            onClick={() => save.run(change())}
          >
            {t("commission.change.save")}
          </Button>
        </>
      }
    >
      <div style={ROWS}>
        {COMMISSION_STEPS.map((step) => (
          <fieldset key={step} style={STEP}>
            <legend style={LABEL}>{t(`commission.columns.${step}`)}</legend>
            <div style={PILLS}>
              {options.map((option) => (
                <ChoicePill
                  key={option.id}
                  surface="admin"
                  selected={picked[step] === option.id}
                  onChange={() =>
                    setPicked((now) => ({ ...now, [step]: option.id }))
                  }
                >
                  {option.name}
                </ChoicePill>
              ))}
              {/* A holder who is not on the list (left or paused) is shown as who holds the step, and cannot be picked. */}
              {options.some(
                (option) => option.id === row.holders[step],
              ) ? null : (
                <ChoicePill
                  key={row.holders[step]}
                  surface="admin"
                  selected={picked[step] === row.holders[step]}
                  disabled
                  onChange={() => undefined}
                >
                  {row.holderNames?.[row.holders[step]] ?? row.holders[step]}
                </ChoicePill>
              )}
            </div>
          </fieldset>
        ))}
        {save.failed ? (
          <span role="alert">{t("commission.change.failed")}</span>
        ) : null}
      </div>
    </Modal>
  );
}
