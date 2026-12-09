import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Card,
  NumberField,
  SettingRow,
  Switch,
  Table,
  WithUnit,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import { useSyncedState } from "../../screens/useSyncedState.ts";
import { BrowserShell } from "../BrowserShell.tsx";
import { CheckList } from "../CheckList.tsx";
import {
  type RuleDecision,
  type RulesPatch,
  type RulesVm,
  parseGap,
} from "./RulesScreen.vm.ts";

// admin/BrowserRules: what an agent may do in the browser (the golden rules table), the checks before a post, pace and proof.
// The fields check what is typed as it is typed and tell the parent only about values that pass. Library parts and tokens
// only (scripts/ss-screen-rules.mjs).

const DECISION: Record<RuleDecision, { tone: BadgeTone; key: string }> = {
  go: { tone: "success", key: "goes" },
  go_up_to_cap: { tone: "success", key: "goes" },
  ask_until_trusted: { tone: "attention", key: "untilTrusted" },
  ask_always: { tone: "attention", key: "always" },
  hand_over: { tone: "danger", key: "handOver" },
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const COLUMN: CSSProperties = {
  flex: "1 1 420px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const MAX_KEEP_DAYS = 365;
const parseDays = (text: string): number | undefined => {
  const trimmed = text.trim();
  if (!/^\d{1,3}$/.test(trimmed)) return undefined;
  const value = Number(trimmed);
  return value >= 1 && value <= MAX_KEEP_DAYS ? value : undefined;
};

export type RulesScreenProps = {
  vm: RulesVm;
  /** Called with each valid change, as it is made. A value that is not valid is not sent. */
  onChange?: (patch: RulesPatch) => void;
};

export function RulesScreen({ vm, onChange }: RulesScreenProps) {
  const ids = useId();
  const { pace, proof } = vm;
  const [oneJob, setOneJob] = useSyncedState(pace.oneJobAtATime);
  const [gap, setGap] = useSyncedState(pace.gapText);
  const [from, setFrom] = useSyncedState(pace.workFrom);
  const [ahead, setAhead] = useSyncedState(pace.scheduleAhead);
  const [keep, setKeep] = useSyncedState(proof.keep);
  const [days, setDays] = useSyncedState(String(proof.days));
  const [saveLink, setSaveLink] = useSyncedState(proof.saveLink);

  const parsedGap = parseGap(gap);
  const gapError =
    "error" in parsedGap
      ? t(`p6.browserRules.errors.gap.${parsedGap.error}`)
      : undefined;
  const fromTrimmed = from.trim();
  const fromError = !TIME.test(fromTrimmed)
    ? t("p6.browserRules.errors.time")
    : fromTrimmed >= pace.workTo
      ? t("p6.browserRules.errors.timeOrder", { end: pace.workTo })
      : undefined;
  const parsedDays = parseDays(days);
  const daysError =
    parsedDays === undefined ? t("p6.browserRules.errors.days") : undefined;

  return (
    <BrowserShell needsCount={vm.needsCount} tabs={vm.tabs} active="rules">
      <Card title={t("p6.browserRules.title")}>
        <Table
          label={t("p6.browserRules.title")}
          columns={[
            {
              key: "label",
              header: t("p6.browserRules.columns.action"),
              hideHeader: true,
              rowHeader: true,
            },
            { key: "example", header: t("p6.browserRules.columns.example") },
            {
              key: "decision",
              header: t("p6.browserRules.columns.decision"),
              hideHeader: true,
            },
          ]}
          rows={vm.table.map((row) => {
            const decision = DECISION[row.decision];
            return {
              id: row.key,
              cells: {
                label: <b>{row.label}</b>,
                example: row.example,
                decision: (
                  <Badge tone={decision.tone} inline>
                    {t(`p6.browserRules.decision.${decision.key}`)}
                  </Badge>
                ),
              },
            };
          })}
        />
      </Card>
      <div style={COLUMNS}>
        <div style={COLUMN}>
          <Card title={t("p6.browserRules.checks.title")}>
            <CheckList
              items={vm.checks.map((check, index) => ({
                id: String(index),
                label: check.text,
                detail: check.note,
                done: true,
              }))}
            />
          </Card>
        </div>
        <div style={COLUMN}>
          <Card title={t("p6.browserRules.pace.title")}>
            <div style={LIST}>
              <SettingRow
                labelId={`${ids}-one`}
                label={t("p6.browserRules.pace.oneJob")}
              >
                <Switch
                  surface="admin"
                  checked={oneJob}
                  labelledBy={`${ids}-one`}
                  onChange={(on) => {
                    setOneJob(on);
                    onChange?.({ pace: { oneJobAtATime: on } });
                  }}
                />
              </SettingRow>
              <SettingRow label={t("p6.browserRules.pace.gap")}>
                <WithUnit unit={t("p6.browserRules.pace.gapUnit")}>
                  <NumberField
                    inputMode="text"
                    ariaLabel={t("p6.browserRules.pace.gapLabel")}
                    value={gap}
                    error={gapError}
                    onChange={(value) => {
                      setGap(value);
                      const next = parseGap(value);
                      if (
                        !("error" in next) &&
                        value.trim() !== pace.gapText.trim()
                      ) {
                        onChange?.({
                          pace: {
                            gapMinutes: { min: next.min, max: next.max },
                          },
                        });
                      }
                    }}
                  />
                </WithUnit>
              </SettingRow>
              <SettingRow label={t("p6.browserRules.pace.between")}>
                <WithUnit
                  unit={t("p6.browserRules.pace.betweenEnd", {
                    end: pace.workTo,
                  })}
                >
                  <NumberField
                    width={120}
                    inputMode="text"
                    ariaLabel={t("p6.browserRules.pace.betweenLabel")}
                    value={from}
                    error={fromError}
                    onChange={(value) => {
                      setFrom(value);
                      const trimmed = value.trim();
                      if (
                        TIME.test(trimmed) &&
                        trimmed < pace.workTo &&
                        trimmed !== pace.workFrom
                      ) {
                        onChange?.({ pace: { workFrom: trimmed } });
                      }
                    }}
                  />
                </WithUnit>
              </SettingRow>
              <SettingRow
                labelId={`${ids}-ahead`}
                label={t("p6.browserRules.pace.ahead")}
                note={t("p6.browserRules.pace.aheadNote")}
              >
                <Switch
                  surface="admin"
                  checked={ahead}
                  labelledBy={`${ids}-ahead`}
                  onChange={(on) => {
                    setAhead(on);
                    onChange?.({ pace: { scheduleAhead: on } });
                  }}
                />
              </SettingRow>
            </div>
          </Card>
        </div>
        <div style={COLUMN}>
          <Card title={t("p6.browserRules.proof.title")}>
            <div style={LIST}>
              <SettingRow
                labelId={`${ids}-keep`}
                label={t("p6.browserRules.proof.keep")}
              >
                <Switch
                  surface="admin"
                  checked={keep}
                  labelledBy={`${ids}-keep`}
                  onChange={(on) => {
                    setKeep(on);
                    onChange?.({ proof: { keep: on } });
                  }}
                />
              </SettingRow>
              <SettingRow label={t("p6.browserRules.proof.days")}>
                <WithUnit unit={t("p6.browserRules.proof.daysUnit")}>
                  <NumberField
                    ariaLabel={t("p6.browserRules.proof.daysLabel")}
                    value={days}
                    error={daysError}
                    onChange={(value) => {
                      setDays(value);
                      const next = parseDays(value);
                      if (next !== undefined && next !== proof.days) {
                        onChange?.({ proof: { days: next } });
                      }
                    }}
                  />
                </WithUnit>
              </SettingRow>
              <SettingRow
                labelId={`${ids}-link`}
                label={t("p6.browserRules.proof.saveLink")}
              >
                <Switch
                  surface="admin"
                  checked={saveLink}
                  labelledBy={`${ids}-link`}
                  onChange={(on) => {
                    setSaveLink(on);
                    onChange?.({ proof: { saveLink: on } });
                  }}
                />
              </SettingRow>
            </div>
          </Card>
        </div>
      </div>
    </BrowserShell>
  );
}
