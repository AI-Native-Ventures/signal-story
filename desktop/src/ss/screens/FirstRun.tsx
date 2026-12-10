import { t } from "@signal-story/i18n";
import {
  Brand,
  Button,
  Card,
  HairlineRow,
  Notice,
  PageTitle,
  StatusBadge,
  StepMarker,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import type { FirstRunContinue, FirstRunVm } from "./FirstRun.vm.ts";
import { useSyncedState } from "./useSyncedState.ts";

// admin/FirstRun and admin/FirstRunUnhealthy: "Set up this computer", a centred card of five steps. The page and the
// step rows are built from tokens and the library's HairlineRow and StepMarker; the step text has no library part
// (15 over 13 with a bold or medium title), so it takes the type tokens.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type FirstRunScreenProps = {
  vm: FirstRunVm;
  /** Continue was clicked on the current step (not while a call is in flight, a name is missing, or a check fails). */
  onContinue?: (next: FirstRunContinue) => void;
  /** "Choose folder" on step 3: the parent opens the native folder picker. */
  onChooseFolder?: () => void;
  /** "Check again" on step 4. */
  onCheckAgain?: () => void;
};

const PAGE: CSSProperties = {
  flex: 1,
  boxSizing: "border-box",
  minHeight: 800,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  padding: "var(--ss-space-32)",
  background: "var(--ss-color-page)",
};
const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: 800,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const CARD: CSSProperties = { width: "100%", maxWidth: 480 };
const LIST: CSSProperties = {
  margin: 0,
  padding: 0,
  display: "flex",
  flexDirection: "column",
};
const MARKER: CSSProperties = { flex: "none", display: "flex", marginTop: 2 };
const TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  fontSize: "var(--ss-type-admin-emphasis-size)",
};
const TEXT_TODO: CSSProperties = {
  ...TEXT,
  fontWeight: "var(--ss-type-helper-weight)",
};
const TEXT_ACTIVE: CSSProperties = {
  ...TEXT,
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const NOTE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const PROBLEM: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
  fontWeight: "var(--ss-type-admin-body-weight)",
  paddingTop: "var(--ss-space-6)",
};
const PROBLEM_HEAD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-10) 0 var(--ss-space-12)",
};
const PROBLEM_NAME: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const PROBLEM_TEXT: CSSProperties = {
  flex: "1 1 200px",
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  color: "var(--ss-color-danger)",
};
const BUTTON_ROW: CSSProperties = { display: "flex" };
const FIELD_ROW: CSSProperties = { display: "flex" };
const FIELD: CSSProperties = {
  flex: "1 1 240px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const FIELD_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const FOLDER: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const FOLDER_PATH: CSSProperties = {
  flex: 1,
  minWidth: 0,
  overflowWrap: "anywhere",
  fontSize: "var(--ss-type-admin-item-size)",
};
const ERROR: CSSProperties = {
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-danger)",
};

type StepSpec = { n: 1 | 2 | 3 | 4 | 5; key: string };
const STEPS: readonly StepSpec[] = [
  { n: 1, key: "signedIn" },
  { n: 2, key: "name" },
  { n: 3, key: "folder" },
  { n: 4, key: "connections" },
  { n: 5, key: "agents" },
];

/** The words under a step: the value chosen once it is done, the plain description before. */
function noteFor(spec: StepSpec, vm: FirstRunVm): string {
  if (spec.n === 1) return vm.signedInAs;
  if (spec.n < vm.step) {
    if (spec.n === 2) return vm.computerName;
    if (spec.n === 3 && vm.buildsFolder) return vm.buildsFolder;
  }
  return t(`firstRun.steps.${spec.key}.note`);
}

/** The first-run card for each step of the view model. */
export function FirstRunScreen({
  vm,
  onContinue,
  onChooseFolder,
  onCheckAgain,
}: FirstRunScreenProps) {
  const folderLabelId = useId();
  const [name, setName] = useSyncedState(vm.computerName);
  const trimmed = name.trim();
  const nameError =
    vm.step === 2 && (trimmed.length === 0 || trimmed.length > 100)
      ? t("firstRun.nameError")
      : undefined;
  const connections = vm.step === 4 ? vm.connections : undefined;
  const blockedByCheck =
    vm.step === 4 && (connections === undefined || connections.state !== "ok");
  const blocked =
    Boolean(vm.busy) ||
    blockedByCheck ||
    (vm.step === 2 && nameError !== undefined);

  const submit = () => {
    if (blocked) return;
    if (vm.step === 2) onContinue?.({ step: 2, computerName: trimmed });
    else onContinue?.({ step: vm.step });
  };

  const continueButton = (
    <Button
      size="admin-40"
      loading={vm.busy}
      disabled={blocked}
      onClick={submit}
    >
      {t("firstRun.continue")}
    </Button>
  );

  return (
    <div style={ROOT}>
      {/* The name board draws its page box without border-box (its 32 of padding is added to the 800, as the
          sign-in form board does); the later step boards are 800 tall. The board is the truth. */}
      <main
        style={vm.step === 2 ? { ...PAGE, boxSizing: "content-box" } : PAGE}
      >
        <div style={CARD}>
          <Card variant="auth">
            <Brand />
            <PageTitle surface="admin">{t("firstRun.title")}</PageTitle>
            <ol style={LIST} aria-label={t("firstRun.stepsLabel")}>
              {STEPS.map((spec) => {
                const state =
                  spec.n < vm.step
                    ? "done"
                    : spec.n === vm.step
                      ? "current"
                      : "todo";
                return (
                  <HairlineRow
                    key={spec.n}
                    as="li"
                    surface="admin"
                    align="start"
                    justify="start"
                    inheritText
                  >
                    <span style={MARKER}>
                      <StepMarker state={state} n={spec.n} surface="admin" />
                    </span>
                    <span style={state === "todo" ? TEXT_TODO : TEXT_ACTIVE}>
                      {t(`firstRun.steps.${spec.key}.title`)}
                      <span style={NOTE}>{noteFor(spec, vm)}</span>
                      {spec.n === 4 && connections?.problem ? (
                        <span style={PROBLEM}>
                          <span style={PROBLEM_HEAD}>
                            <span style={PROBLEM_NAME}>
                              {connections.problem.name}
                            </span>
                            <StatusBadge status="needs-attention" />
                          </span>
                          <Notice surface="admin" tone="danger" layout="row">
                            <span style={PROBLEM_TEXT}>
                              {connections.problem.message}
                            </span>
                            <Button
                              size="admin-34"
                              variant="secondary"
                              onClick={() => onCheckAgain?.()}
                            >
                              {t("firstRun.checkAgain")}
                            </Button>
                          </Notice>
                        </span>
                      ) : null}
                    </span>
                  </HairlineRow>
                );
              })}
            </ol>
            {vm.step === 2 ? (
              <div style={FIELD_ROW}>
                <div style={FIELD}>
                  <TextField
                    label={t("firstRun.nameLabel")}
                    value={name}
                    onChange={setName}
                    error={vm.error ?? nameError}
                  />
                </div>
              </div>
            ) : null}
            {vm.step === 3 ? (
              <div style={FIELD}>
                <span id={folderLabelId} style={FIELD_LABEL}>
                  {t("firstRun.folderLabel")}
                </span>
                <div style={FOLDER}>
                  <span style={FOLDER_PATH}>{vm.buildsFolder}</span>
                  <Button
                    size="admin-36"
                    variant="secondary"
                    onClick={() => onChooseFolder?.()}
                  >
                    {t("firstRun.chooseFolder")}
                  </Button>
                </div>
                {vm.error ? (
                  <span role="alert" style={ERROR}>
                    {vm.error}
                  </span>
                ) : null}
              </div>
            ) : null}
            {(vm.step === 4 || vm.step === 5) && vm.error ? (
              <span role="alert" style={ERROR}>
                {vm.error}
              </span>
            ) : null}
            {vm.step === 2 ? (
              continueButton
            ) : (
              <div style={BUTTON_ROW}>{continueButton}</div>
            )}
          </Card>
        </div>
      </main>
    </div>
  );
}
