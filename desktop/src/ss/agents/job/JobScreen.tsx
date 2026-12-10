import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Breadcrumb,
  Button,
  Card,
  FactRows,
  HairlineRow,
  isPlainLeftClick,
  PageTitle,
  StepMarker,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useGuardedAction } from "../../shared/useGuardedAction.ts";
import { rand } from "../../screens/pipelineFormat.ts";
import type { JobVm } from "./JobScreen.vm.ts";

// admin/Job: one job. The trail (Agents / the agent / Work), the title with its state and the two things a person can do, then
// what the agent did step by step, the facts about the run and the tools it used. Library parts and tokens.

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const TITLE: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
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
const MAIN_COLUMN: CSSProperties = {
  flex: "2 1 480px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "1 1 300px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const STEPS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const MARKER: CSSProperties = {
  flex: "none",
  display: "flex",
  marginTop: "var(--ss-space-2)",
};
const STEP_TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const STEP_DETAIL: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const STEP_TIME: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const TAGS: CSSProperties = {
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-6)",
};
const FAILED: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
  color: "var(--ss-color-danger)",
};

export type JobScreenProps = {
  vm: JobVm;
  /** Open the preview was pressed. */
  onOpenPreview?: () => void;
  /**
   * Run it again was pressed. One press is one run: the button waits (its ring shows) until this settles, and a second press
   * in that time does nothing. A rejection says so under the title and the button can be pressed again.
   */
  onRunAgain?: () => Promise<void> | void;
};

/** One job: what the agent did and how the run went. */
export function JobScreen({ vm, onOpenPreview, onRunAgain }: JobScreenProps) {
  // One press is one run: the guard holds a second press off while the first is on its way, and keeps a refusal to show.
  const runAgain = useGuardedAction(onRunAgain, "Run it again");
  const { facts, agent } = vm;

  return (
    <AdminShell
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
      <Breadcrumb
        items={[
          { label: t("p6.agentFrame.agents"), href: "#agents/overview" },
          { label: agent.name, href: `#agent/${agent.id}/profile` },
          { label: t("p6.agentJob.work"), href: `#agent/${agent.id}/work` },
        ]}
      />
      <div style={HEAD}>
        <div style={TITLE}>
          <PageTitle surface="admin">{vm.title}</PageTitle>
          <Badge tone={vm.stateTone}>{vm.state}</Badge>
        </div>
        <div style={ACTIONS}>
          {vm.actions.map((action) =>
            action === "open_preview" ? (
              <Button
                key={action}
                size="admin-34"
                variant="secondary"
                href="#preview"
                onClick={(event) => {
                  if (!onOpenPreview || !isPlainLeftClick(event)) return;
                  event.preventDefault();
                  onOpenPreview();
                }}
              >
                {t("p6.agentJob.openPreview")}
              </Button>
            ) : (
              <Button
                key={action}
                size="admin-40"
                variant="primary"
                loading={runAgain.pending}
                onClick={() => runAgain.run()}
              >
                {t("p6.agentJob.runAgain")}
              </Button>
            ),
          )}
        </div>
      </div>
      {runAgain.failed ? (
        <span role="alert" style={FAILED}>
          {t("p6.agentJob.actionFailed")}
        </span>
      ) : null}
      <div style={COLUMNS}>
        <div style={MAIN_COLUMN}>
          <Card title={t("p6.agentJob.steps.title")}>
            <ol style={STEPS}>
              {vm.steps.map((step, index) => (
                <HairlineRow
                  // Two steps can read alike (a check run twice), so the position is the identity.
                  // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
                  key={index}
                  as="li"
                  surface="admin"
                  align="start"
                  gap={12}
                >
                  <span style={MARKER}>
                    <StepMarker
                      surface="admin"
                      state={step.warn ? "alert" : "done"}
                    />
                  </span>
                  <span style={STEP_TEXT}>
                    {step.label}
                    <span style={STEP_DETAIL}>{step.detail}</span>
                  </span>
                  <span style={STEP_TIME}>
                    {t("p6.agentJob.steps.minutes", { n: step.minutes })}
                  </span>
                </HairlineRow>
              ))}
            </ol>
          </Card>
        </div>
        <div style={SIDE_COLUMN}>
          <Card title={t("p6.agentJob.facts.title")}>
            <FactRows
              rows={[
                {
                  id: "started",
                  label: t("p6.agentJob.facts.started"),
                  value: facts.started,
                },
                {
                  id: "took",
                  label: t("p6.agentJob.facts.took"),
                  value: facts.took,
                },
                {
                  id: "cost",
                  label: t("p6.agentJob.facts.cost"),
                  value: rand(facts.costCents / 100),
                },
                {
                  id: "ranOn",
                  label: t("p6.agentJob.facts.ranOn"),
                  value: facts.ranOn,
                },
                {
                  id: "askedBy",
                  label: t("p6.agentJob.facts.askedBy"),
                  value: facts.askedBy,
                },
              ]}
            />
          </Card>
          <Card title={t("p6.agentJob.used.title")}>
            <ul style={TAGS}>
              {facts.used.map((item, index) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
                <li key={`${index}:${item}`}>
                  <Badge tone="neutral">{item}</Badge>
                </li>
              ))}
            </ul>
          </Card>
        </div>
      </div>
    </AdminShell>
  );
}
