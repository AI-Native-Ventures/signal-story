import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Card,
  HairlineRow,
  Switch,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import { UnsavedBar } from "../../screens/UnsavedBar.tsx";
import { useSettingsDraft } from "../../screens/useSettingsDraft.ts";
import { AgentFrame, type AgentFrameTab } from "../AgentFrame.tsx";
import { ChangesList } from "../ChangesList.tsx";
import { InstructionList } from "./InstructionList.tsx";
import { LimitsCard } from "./LimitsCard.tsx";
import { MayDoMatrix } from "./MayDoMatrix.tsx";
import {
  applyChange,
  type RulesChange,
  type RulesDraft,
  type RulesVm,
  validate,
} from "./RulesScreen.vm.ts";

// admin/AgentRules: one agent's Instructions and limits tab. The header and tab strip are AgentFrame. Below it, two columns:
// the instructions and what the agent may do, then its limits, its checks and the changes made so far. A person's edits are a
// draft the screen keeps (as the Settings screens do); the unsaved bar sends all of them in one Save and keeps them if it fails.

const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN_COLUMN: CSSProperties = {
  flex: "2 1 560px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "1 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const CHECK_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-body-size)",
  fontWeight: "var(--ss-type-admin-body-weight)",
};

const toDraft = (vm: RulesVm): RulesDraft => ({
  instructions: vm.instructions,
  mayDo: vm.mayDo,
  limits: vm.limits,
  checks: vm.checks,
  spotCheckOn: vm.spotCheckOn,
});

/** What a field holds, to tell whether a message from the server is still about it. */
function fieldText(draft: RulesDraft, key: string): string | undefined {
  return (
    draft.instructions.find((item) => item.id === key)?.text ??
    draft.limits.find((row) => row.key === key)?.value
  );
}

export type RulesScreenProps = {
  vm: RulesVm;
  /** An edit was made to the draft, with what changed. A limit that is not a number is reported too (Save stays blocked until it is fixed). Nothing is saved by it. */
  onChange?: (change: RulesChange) => void;
  /** Save changes was pressed: everything on the page as it stands, in one call. A rejection keeps the edits and the bar. */
  onSave?: (draft: RulesDraft) => Promise<void> | void;
  /** Undo was pressed. */
  onUndo?: () => void;
  /** The On switch was used; `on` is the value it asks for. The switch moves only when `vm.agent.on` changes. */
  onToggleOn?: (on: boolean) => void;
  /** Pause was pressed. */
  onPause?: () => void;
  /** "Talk to <agent>" was pressed. */
  onTalk?: () => void;
  /** A tab other than this one or Talk was pressed, or the Version button (History). */
  onTab?: (tab: AgentFrameTab) => void;
};

/** One agent's Instructions and limits tab. */
export function RulesScreen({
  vm,
  onChange,
  onSave,
  onUndo,
  onToggleOn,
  onPause,
  onTalk,
  onTab,
}: RulesScreenProps) {
  const ids = useId();
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft({ ...vm, unsaved: vm.dirty }, toDraft);

  const keys = [
    ...draft.instructions.map((item) => item.id),
    ...draft.limits.map((row) => row.key),
  ];
  const local = validate(draft);
  const serverFields = failure?.fields ?? {};
  const message = (key: string): string | undefined => {
    const code = local[key];
    if (code === "empty") return t("p6.agentRules.editor.empty");
    if (code === "tooLong") return t("p6.agentRules.editor.tooLong");
    if (code === "numbersOnly") return t("p6.agentRules.limits.numbersOnly");
    const sent = serverFields[key];
    if (sent !== undefined) return sent;
    // A message the model came with is about the saved value: it goes once the field is edited.
    return fieldText(draft, key) === fieldText(base, key)
      ? vm.errors[key]
      : undefined;
  };
  const blocked = keys.some((key) => message(key) !== undefined);
  const unplaced =
    failure !== undefined &&
    (failure.general ||
      Object.keys(serverFields).some((key) => !keys.includes(key)));

  /** Applies an edit to the draft and tells the parent what it was. */
  const change = (edited: RulesChange, clears: readonly string[] = []) => {
    edit((d) => applyChange(d, edited), clears);
    onChange?.(edited);
  };

  const navigate = (tab: AgentFrameTab) => {
    if (tab === "talk") onTalk?.();
    else if (tab !== "rules") onTab?.(tab);
  };

  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <AgentFrame
        agent={vm.agent}
        tab="rules"
        onToggle={onToggleOn}
        onPause={onPause}
        onNavigate={navigate}
      >
        <div style={COLUMNS}>
          <div style={MAIN_COLUMN}>
            <InstructionList
              agentId={vm.agent.id}
              version={vm.version}
              instructions={draft.instructions}
              fieldError={message}
              onEdit={(id, text) =>
                change({ kind: "instruction", id, text }, [id])
              }
              onAdd={(text) => change({ kind: "add", text })}
              onVersions={() => onTab?.("history")}
            />
            <MayDoMatrix
              agentName={vm.agent.name}
              rows={draft.mayDo}
              onLevel={(key, level) => change({ kind: "level", key, level })}
            />
          </div>
          <div style={SIDE_COLUMN}>
            <LimitsCard
              rows={draft.limits}
              fieldError={message}
              onLimit={(key, value) =>
                change({ kind: "limit", key, value }, [key])
              }
            />
            <Card title={t("p6.agentRules.checks.title")}>
              <div style={LIST}>
                {draft.checks.map((check) => (
                  <HairlineRow key={check.key} surface="admin">
                    <span id={`${ids}-${check.key}`} style={CHECK_LABEL}>
                      {check.label}
                    </span>
                    <Switch
                      surface="admin"
                      checked={check.on}
                      labelledBy={`${ids}-${check.key}`}
                      onChange={(on) =>
                        change({ kind: "check", key: check.key, on })
                      }
                    />
                  </HairlineRow>
                ))}
                <HairlineRow surface="admin">
                  <span id={`${ids}-spot`} style={CHECK_LABEL}>
                    {t("p6.agentRules.checks.spotCheck", {
                      n: vm.spotCheckEvery,
                    })}
                  </span>
                  <Switch
                    surface="admin"
                    checked={draft.spotCheckOn}
                    labelledBy={`${ids}-spot`}
                    onChange={(on) => change({ kind: "spotCheck", on })}
                  />
                </HairlineRow>
              </div>
            </Card>
            <ChangesList
              title={t("p6.agentRules.changes.title")}
              changes={vm.changes}
            />
          </div>
        </div>
        {visible ? (
          <UnsavedBar
            saveBlocked={blocked}
            saving={saving}
            failed={unplaced}
            failedText={t("p6.agentRules.actionFailed")}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              if (blocked) return;
              void save(() => onSave?.(draft));
            }}
          />
        ) : null}
      </AgentFrame>
    </AdminShell>
  );
}
