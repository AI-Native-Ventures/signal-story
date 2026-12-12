import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  type AgentName,
  AgentPortrait,
  Badge,
  Card,
  ChoicePill,
  NumberField,
  PageTitle,
  SettingRow,
  StatTile,
  Switch,
  Table,
  WithUnit,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import { count } from "../../screens/pipelineFormat.ts";
import { TestModeBanner, TestModeBlock } from "../../screens/TestMode.tsx";
import { UnsavedBar } from "../../screens/UnsavedBar.tsx";
import { useSettingsDraft } from "../../screens/useSettingsDraft.ts";
import { AgentsSubNav } from "../AgentsSubNav.tsx";
import { TileRow } from "../TileRow.tsx";
import {
  type AtCap,
  type ControlChange,
  type ControlDraft,
  type ControlVm,
  type FailThen,
  applyChange,
  capKey,
  toDraft,
  validate,
} from "./ControlScreen.vm.ts";

// admin/AgentsControl: Agents, budgets and schedules. Four tiles for today and the month, the seven agents with the most each
// may do a day and an On switch, then three cards: what happens at a cap, what happens when an agent fails, and Test mode.
// Library parts and tokens only. The caps, the switches and the choices are a draft the screen keeps (as the Settings screens
// do): the unsaved bar sends all of them in one Save and keeps them if it fails. Test mode is NOT part of the draft: it is a
// live switch that asks before it goes off (the Test mode block from the Phase 2 panel).

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const COLUMN: CSSProperties = {
  flex: "1 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-stat-caption-size)",
  fontWeight: "var(--ss-type-stat-caption-weight)",
};
const LINK: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  color: "inherit",
  textDecoration: "none",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const ROLE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

/** Two or more choices on one line, one picked. A group named by the words beside it. */
function Choices<T extends string>({
  value,
  options,
  labelledBy,
  onPick,
}: {
  value: T;
  options: readonly { value: T; label: string }[];
  labelledBy: string;
  onPick: (value: T) => void;
}) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
    <div role="group" aria-labelledby={labelledBy} style={PILLS}>
      {options.map((option) => (
        <ChoicePill
          key={option.value}
          surface="admin"
          selected={value === option.value}
          onChange={() => {
            if (value !== option.value) onPick(option.value);
          }}
        >
          {option.label}
        </ChoicePill>
      ))}
    </div>
  );
}

export type ControlScreenProps = {
  vm: ControlVm;
  /** An edit was made to the draft, with what changed. A number that is not allowed is reported too (Save stays blocked until it is fixed). Nothing is saved by it. */
  onChange?: (change: ControlChange) => void;
  /** Save changes was pressed: everything on the page as it stands, in one call. A rejection keeps the edits and the bar. */
  onSave?: (draft: ControlDraft) => Promise<void> | void;
  /** Undo was pressed. */
  onUndo?: () => void;
  /** The global Test mode switch: `on` is the value it asks for. Turning it off is asked first. It moves only when `vm.testMode.on` changes. */
  onTestMode?: (on: boolean) => void;
  /** One agent's own Test mode switch. */
  onAgentTestMode?: (id: string, on: boolean) => void;
  /** A plain left click on an agent's name. A Cmd or Ctrl click opens the link in a new tab. */
  onOpenAgent?: (slug: AgentName) => void;
};

/** Agents: budgets and schedules. */
export function ControlScreen({
  vm,
  onChange,
  onSave,
  onUndo,
  onTestMode,
  onAgentTestMode,
  onOpenAgent,
}: ControlScreenProps) {
  const ids = useId();
  const { draft, visible, saving, failure, edit, undo, save } =
    useSettingsDraft({ ...vm, unsaved: vm.dirty }, toDraft);

  const keys = [
    ...draft.agents.map((a) => capKey(a.slug)),
    "warnPercent",
    "retries",
  ];
  const local = validate(draft);
  const serverFields = failure?.fields ?? {};
  const message = (key: string): string | undefined =>
    local[key] === "numbersOnly"
      ? t("p6.agentsControl.errors.numbersOnly")
      : serverFields[key];
  const blocked = keys.some((key) => message(key) !== undefined);
  const unplaced =
    failure !== undefined &&
    (failure.general ||
      Object.keys(serverFields).some((key) => !keys.includes(key)));

  /** Applies an edit to the draft and tells the parent what it was. */
  const change = (edited: ControlChange, clears: readonly string[] = []) => {
    edit((d) => applyChange(d, edited), clears);
    onChange?.(edited);
  };

  const { totals } = vm;
  const rows = vm.agents.map((agent) => ({
    agent,
    draft: draft.agents.find((a) => a.slug === agent.slug),
  }));

  const atCapId = `${ids}-atcap`;
  const thenId = `${ids}-then`;
  const whatsappId = `${ids}-whatsapp`;

  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEAD}>
        <PageTitle surface="admin">{t("p6.agentsControl.title")}</PageTitle>
        <div style={ACTIONS}>
          <TestModeBanner on={vm.testMode.on} />
        </div>
      </div>
      <AgentsSubNav active="control" />
      <TileRow>
        <StatTile
          label={t("p6.agentsControl.tiles.jobsToday")}
          value={count(totals.jobsToday)}
          caption={
            <span style={{ ...MUTED, ...CAPTION }}>
              {t("p6.agentsControl.tiles.ofAllowed", {
                allowed: count(totals.allowed),
              })}
            </span>
          }
        />
        <StatTile
          label={t("p6.agentsControl.tiles.jobsMonth")}
          value={count(totals.jobsMonth)}
        />
        <StatTile
          label={t("p6.agentsControl.tiles.capped")}
          value={count(totals.cappedThisMonth)}
        />
        <StatTile
          label={t("p6.agentsControl.tiles.perClient")}
          value={t("p6.agentsControl.tiles.perDay", {
            count: count(totals.perClientPerDay),
          })}
        />
      </TileRow>
      <Card>
        <Table
          label={t("p6.agentsControl.table.label")}
          columns={[
            {
              key: "agent",
              header: t("p6.agentsControl.table.agent"),
              rowHeader: true,
            },
            { key: "runsOn", header: t("p6.agentsControl.table.runsOn") },
            { key: "works", header: t("p6.agentsControl.table.works") },
            { key: "canDo", header: t("p6.agentsControl.table.canDo") },
            {
              key: "doneToday",
              header: t("p6.agentsControl.table.doneToday"),
              align: "right",
            },
            { key: "on", header: t("p6.agentsControl.table.on") },
          ]}
          rows={rows.map(({ agent, draft: row }) => {
            const name = t(`status.agents.${agent.slug}`);
            return {
              id: agent.slug,
              cells: {
                agent: (
                  <a
                    href={`#agent/${agent.slug}`}
                    style={LINK}
                    onClick={(event) => {
                      if (!onOpenAgent || !isPlainLeftClick(event)) return;
                      event.preventDefault();
                      onOpenAgent(agent.slug);
                    }}
                  >
                    <AgentPortrait agent={agent.slug} size={40} decorative />
                    <span>
                      <span style={NAME}>{name}</span>
                      <span style={ROLE}>
                        {t(`computer.agentRoles.${agent.slug}`)}
                      </span>
                    </span>
                  </a>
                ),
                runsOn: (
                  <Badge tone={agent.runsHere ? "info" : "neutral"} inline>
                    {agent.runsOn}
                  </Badge>
                ),
                works: agent.works,
                canDo: (
                  <WithUnit unit={t("p6.agentsControl.table.unit")}>
                    <NumberField
                      ariaLabel={t("p6.agentsControl.table.capLabel", { name })}
                      value={row?.cap ?? String(agent.dailyCap)}
                      error={message(capKey(agent.slug))}
                      onChange={(value) =>
                        change({ kind: "cap", slug: agent.slug, value }, [
                          capKey(agent.slug),
                        ])
                      }
                    />
                  </WithUnit>
                ),
                doneToday: count(agent.doneToday),
                on: (
                  <Switch
                    surface="admin"
                    checked={row?.on ?? agent.on}
                    label={t("p6.agentsControl.table.switch", { name })}
                    onChange={(on) =>
                      change({ kind: "agentOn", slug: agent.slug, on })
                    }
                  />
                ),
              },
            };
          })}
        />
      </Card>
      <div style={COLUMNS}>
        <div style={COLUMN}>
          <Card title={t("p6.agentsControl.atCap.title")}>
            <div style={STACK}>
              <SettingRow
                labelId={atCapId}
                label={t("p6.agentsControl.atCap.agent")}
              >
                <Choices<AtCap>
                  value={draft.atCap}
                  labelledBy={atCapId}
                  options={[
                    {
                      value: "pause",
                      label: t("p6.agentsControl.atCap.pause"),
                    },
                    {
                      value: "continue",
                      label: t("p6.agentsControl.atCap.continue"),
                    },
                  ]}
                  onPick={(value) => change({ kind: "atCap", value })}
                />
              </SettingRow>
              <SettingRow label={t("p6.agentsControl.atCap.warn")}>
                <WithUnit unit={t("p6.agentsControl.atCap.percent")}>
                  <NumberField
                    ariaLabel={t("p6.agentsControl.atCap.warn")}
                    value={draft.warnPercent}
                    error={message("warnPercent")}
                    onChange={(value) =>
                      change({ kind: "warnPercent", value }, ["warnPercent"])
                    }
                  />
                </WithUnit>
              </SettingRow>
            </div>
          </Card>
        </div>
        <div style={COLUMN}>
          <Card title={t("p6.agentsControl.fails.title")}>
            <div style={STACK}>
              <SettingRow label={t("p6.agentsControl.fails.retry")}>
                <WithUnit unit={t("p6.agentsControl.fails.times")}>
                  <NumberField
                    ariaLabel={t("p6.agentsControl.fails.retry")}
                    value={draft.retries}
                    error={message("retries")}
                    onChange={(value) =>
                      change({ kind: "retries", value }, ["retries"])
                    }
                  />
                </WithUnit>
              </SettingRow>
              <SettingRow
                labelId={thenId}
                label={t("p6.agentsControl.fails.then")}
              >
                <Choices<FailThen>
                  value={draft.then}
                  labelledBy={thenId}
                  options={[
                    {
                      value: "needs_person",
                      label: t("p6.agentsControl.fails.needsPerson"),
                    },
                    {
                      value: "skip",
                      label: t("p6.agentsControl.fails.skip"),
                    },
                  ]}
                  onPick={(value) => change({ kind: "then", value })}
                />
              </SettingRow>
              <SettingRow
                labelId={whatsappId}
                label={t("p6.agentsControl.fails.whatsapp")}
              >
                <Switch
                  surface="admin"
                  checked={draft.alertWhatsApp}
                  labelledBy={whatsappId}
                  onChange={(on) => change({ kind: "alertWhatsApp", on })}
                />
              </SettingRow>
            </div>
          </Card>
        </div>
        <div style={COLUMN}>
          <TestModeBlock
            fill
            vm={{
              global: vm.testMode.on,
              agents: vm.testMode.perAgent,
            }}
            onChange={onTestMode}
            onAgentChange={onAgentTestMode}
          />
        </div>
      </div>
      {visible ? (
        <UnsavedBar
          saveBlocked={blocked}
          saving={saving}
          failed={unplaced}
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
    </AdminShell>
  );
}
