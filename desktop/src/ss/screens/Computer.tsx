import { t } from "@signal-story/i18n";
import {
  AgentPortrait,
  Badge,
  type BadgeTone,
  Button,
  Card,
  HairlineRow,
  NumberField,
  SettingRow,
  SettingsLayout,
  Switch,
  Table,
  TextLink,
  WithUnit,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useId } from "react";
import type {
  ComputerListStatus,
  ComputerPatch,
  ComputerVm,
} from "./Computer.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/Computer: Settings, This computer. The computers that can run the agents, the one this app is open on, where
// each agent runs, and how this computer behaves while they work. Library components throughout; the frame is the
// library's SettingsLayout. Only the takeover minutes are a saved setting in Phase 1 (`computers.takeover_minutes`);
// the other four controls are reported to the parent, which decides what to do with them.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ComputerScreenProps = {
  vm: ComputerVm;
  /** Called with each valid edit as it is made. */
  onChange?: (patch: ComputerPatch) => void;
  /**
   * Called once with everything changed since the last save, when Save is clicked and no field shows an error. The bar
   * and the edits stay until the promise resolves. Reject with a `SettingsSaveError` to show the server's message under
   * each field it names; any other rejection shows "Your changes were not saved. Try again." in the bar.
   */
  onSave?: (patch: ComputerPatch) => Promise<void> | void;
  onUndo?: () => void;
  /** "Link another": the parent starts the first-run flow for a second computer. */
  onLinkAnother?: () => void;
  /** "Update to x": the parent asks the app to take the canary update. */
  onUpdate?: () => void;
};

/** What the person edits. Numbers are kept as typed so a half-typed value is not lost. */
type Draft = {
  takeover: string;
  keepAwake: boolean;
  openAtStart: boolean;
  pluggedInOnly: boolean;
  offHours: string;
};

const toDraft = (vm: ComputerVm): Draft => ({
  takeover: String(vm.takeoverMinutes),
  keepAwake: vm.keepAwake,
  openAtStart: vm.openAtStart,
  pluggedInOnly: vm.pluggedInOnly,
  offHours: String(vm.offHours),
});

// The settings table: `computers.takeover_minutes` is a whole number from 1 to 120. The off-hours limit has no setting
// yet; a whole number of hours from 1 to 72 keeps it sensible.
const TAKEOVER_MIN = 1;
const TAKEOVER_MAX = 120;
const OFF_HOURS_MIN = 1;
const OFF_HOURS_MAX = 72;
const WHOLE = /^\d{1,3}$/;
const whole = (text: string) =>
  WHOLE.test(text.trim()) ? Number(text.trim()) : undefined;

type Errors = { takeover?: string; offHours?: string };

function errorsOf(draft: Draft): Errors {
  const errors: Errors = {};
  const takeover = whole(draft.takeover);
  if (
    takeover === undefined ||
    takeover < TAKEOVER_MIN ||
    takeover > TAKEOVER_MAX
  )
    errors.takeover = t("computer.errors.takeover", {
      min: TAKEOVER_MIN,
      max: TAKEOVER_MAX,
    });
  const hours = whole(draft.offHours);
  if (hours === undefined || hours < OFF_HOURS_MIN || hours > OFF_HOURS_MAX)
    errors.offHours = t("computer.errors.offHours", {
      min: OFF_HOURS_MIN,
      max: OFF_HOURS_MAX,
    });
  return errors;
}

/** What differs between two drafts, with parsed values. Fields that do not pass the checks are left out. */
function patchOf(from: Draft, to: Draft): ComputerPatch {
  const patch: ComputerPatch = {};
  const errors = errorsOf(to);
  if (to.takeover !== from.takeover && !errors.takeover)
    patch.takeoverMinutes = whole(to.takeover);
  if (to.keepAwake !== from.keepAwake) patch.keepAwake = to.keepAwake;
  if (to.openAtStart !== from.openAtStart) patch.openAtStart = to.openAtStart;
  if (to.pluggedInOnly !== from.pluggedInOnly)
    patch.pluggedInOnly = to.pluggedInOnly;
  if (to.offHours !== from.offHours && !errors.offHours)
    patch.offHours = whole(to.offHours);
  return patch;
}

const COMPUTER_NAME: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const LIST_TONE: Record<ComputerListStatus, BadgeTone> = {
  working: "success",
  "standing-by": "neutral",
  offline: "danger",
};
const LIST_KEY: Record<ComputerListStatus, string> = {
  working: "computer.status.working",
  "standing-by": "computer.status.standingBy",
  offline: "computer.status.offline",
};

const ROWS: CSSProperties = { display: "flex", flexDirection: "column" };
const LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const AGENT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const AGENT_NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const AGENT_ROLE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-caption-weight)",
  color: "var(--ss-color-muted)",
};

/** One "label ... value" line of the details card. */
function Fact({
  label,
  last = false,
  children,
}: {
  label: string;
  last?: boolean;
  children: ReactNode;
}) {
  return (
    <HairlineRow surface="admin" ruled={!last}>
      <span style={LABEL}>{label}</span>
      <span style={VALUE}>{children}</span>
    </HairlineRow>
  );
}

/** Settings, This computer. */
export function ComputerScreen({
  vm,
  onChange,
  onSave,
  onUndo,
  onLinkAnother,
  onUpdate,
}: ComputerScreenProps) {
  const ids = useId();
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft);
  const errors = errorsOf(draft);
  const server = failure?.fields ?? {};

  /** Applies an edit to the draft and tells the parent what it changed, when the change is valid. */
  const change = (
    update: (d: Draft) => Draft,
    only: keyof ComputerPatch,
    clears: readonly string[] = [],
  ) => {
    const next = update(draft);
    edit(() => next, clears);
    const value = patchOf(draft, next)[only];
    if (value !== undefined) onChange?.({ [only]: value });
  };

  // A server message with no field on this screen to sit under still has to be said.
  const shownKeys = new Set(["takeoverMinutes", "offHours"]);
  const unplaced =
    failure !== undefined &&
    (failure.general || Object.keys(server).some((k) => !shownKeys.has(k)));

  const computerRows = vm.computers.map((c) => ({
    id: c.id,
    cells: {
      name: <span style={COMPUTER_NAME}>{c.name}</span>,
      note: c.note,
      agents: c.agents,
      status: (
        <Badge inline tone={LIST_TONE[c.status]}>
          {t(LIST_KEY[c.status])}
        </Badge>
      ),
    },
  }));

  const agentRows = vm.agents.map((a) => ({
    id: a.agent,
    cells: {
      agent: (
        <span style={AGENT}>
          <AgentPortrait agent={a.agent} size={40} decorative />
          <span>
            <span style={AGENT_NAME}>{a.name}</span>
            <span style={AGENT_ROLE}>{a.role}</span>
          </span>
        </span>
      ),
      runsOn: a.runsOn,
      now: a.now ?? "",
      state: a.state ? (
        <Badge inline tone={a.state === "running" ? "success" : "neutral"}>
          {t(`computer.agentState.${a.state}`)}
        </Badge>
      ) : (
        ""
      ),
    },
  }));

  const hereBadge = !vm.here.online ? (
    <Badge tone="danger">{t("computer.here.offline")}</Badge>
  ) : vm.here.awake ? (
    <Badge tone="success">{t("computer.here.onlineAwake")}</Badge>
  ) : (
    <Badge tone="neutral">{t("computer.here.online")}</Badge>
  );

  const facts: [string, ReactNode][] = [
    [
      t("computer.here.app"),
      <>
        {t("computer.here.version", { version: vm.here.version })}
        {vm.here.updateTo ? (
          <>
            {" "}
            <TextLink
              href="#update"
              onClick={(event) => {
                if (isPlainLeftClick(event)) event.preventDefault();
                onUpdate?.();
              }}
            >
              {t("computer.here.update", { version: vm.here.updateTo })}
            </TextLink>
          </>
        ) : null}
      </>,
    ],
    [t("computer.here.folder"), vm.here.buildsFolder],
    [t("computer.here.jobs"), String(vm.here.jobsWaiting)],
  ];
  if (vm.here.lastOff)
    facts.push([t("computer.here.lastOff"), vm.here.lastOff]);

  const blocked = Boolean(errors.takeover || errors.offHours);
  return (
    <SettingsLayout
      active="computer"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("computer.title")}
      after={
        visible ? (
          <UnsavedBar
            saveBlocked={blocked}
            saving={saving}
            failed={unplaced}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              const patch = patchOf(base, draft);
              void save(() =>
                Object.keys(patch).length > 0 ? onSave?.(patch) : undefined,
              );
            }}
          />
        ) : undefined
      }
    >
      <Card
        title={t("computer.computers.title")}
        action={
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onLinkAnother?.()}
          >
            {t("computer.computers.linkAnother")}
          </Button>
        }
      >
        <Table
          label={t("computer.computers.tableLabel")}
          columns={[
            { key: "name", header: t("computer.computers.columns.computer") },
            {
              key: "note",
              header: t("computer.computers.columns.note"),
              hideHeader: true,
            },
            { key: "agents", header: t("computer.computers.columns.agents") },
            {
              key: "status",
              header: t("computer.computers.columns.status"),
              hideHeader: true,
            },
          ]}
          rows={computerRows}
        />
        <div style={ROWS}>
          <SettingRow label={t("computer.takeover.label")}>
            <WithUnit unit={t("computer.takeover.unit")}>
              <NumberField
                ariaLabel={t("computer.takeover.aria")}
                value={draft.takeover}
                error={errors.takeover ?? server.takeoverMinutes}
                onChange={(value) =>
                  change(
                    (d) => ({ ...d, takeover: value }),
                    "takeoverMinutes",
                    ["takeoverMinutes"],
                  )
                }
              />
            </WithUnit>
          </SettingRow>
        </div>
      </Card>
      <Card title={vm.here.name} action={hereBadge}>
        <div style={ROWS}>
          {facts.map(([label, value], i) => (
            <Fact key={label} label={label} last={i === facts.length - 1}>
              {value}
            </Fact>
          ))}
        </div>
      </Card>
      <Card title={t("computer.agents.title")}>
        <Table
          label={t("computer.agents.tableLabel")}
          columns={[
            { key: "agent", header: t("computer.agents.columns.agent") },
            { key: "runsOn", header: t("computer.agents.columns.runsOn") },
            { key: "now", header: t("computer.agents.columns.now") },
            {
              key: "state",
              header: t("computer.agents.columns.state"),
              hideHeader: true,
            },
          ]}
          rows={agentRows}
        />
      </Card>
      <Card title={t("computer.work.title")}>
        <div style={ROWS}>
          <SettingRow
            labelId={`${ids}-awake`}
            label={t("computer.work.keepAwake")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-awake`}
              checked={draft.keepAwake}
              onChange={(checked) =>
                change((d) => ({ ...d, keepAwake: checked }), "keepAwake")
              }
            />
          </SettingRow>
          <SettingRow
            labelId={`${ids}-start`}
            label={t("computer.work.openAtStart")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-start`}
              checked={draft.openAtStart}
              onChange={(checked) =>
                change((d) => ({ ...d, openAtStart: checked }), "openAtStart")
              }
            />
          </SettingRow>
          <SettingRow
            labelId={`${ids}-plugged`}
            label={t("computer.work.pluggedIn")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-plugged`}
              checked={draft.pluggedInOnly}
              onChange={(checked) =>
                change(
                  (d) => ({ ...d, pluggedInOnly: checked }),
                  "pluggedInOnly",
                )
              }
            />
          </SettingRow>
          <SettingRow label={t("computer.work.offFor")}>
            <WithUnit unit={t("computer.work.offUnit")}>
              <NumberField
                ariaLabel={t("computer.work.offAria")}
                value={draft.offHours}
                error={errors.offHours ?? server.offHours}
                onChange={(value) =>
                  change((d) => ({ ...d, offHours: value }), "offHours", [
                    "offHours",
                  ])
                }
              />
            </WithUnit>
          </SettingRow>
        </div>
      </Card>
    </SettingsLayout>
  );
}
