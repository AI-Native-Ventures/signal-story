import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AgentPortrait,
  Button,
  ModalSurface,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { FactRows } from "../../browser/FactRows.tsx";
import type { ProblemVm } from "./ProblemScreen.vm.ts";

// admin/AgentProblem: "<Agent> has stopped", over the admin pages. A box on the modal backdrop colour: who stopped and why,
// since when, what waits because of it, that everything else runs on, and two buttons. Library parts and tokens only
// (scripts/ss-screen-rules.mjs).

const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: "47.5rem",
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const BACKDROP: CSSProperties = {
  flex: "999 1 560px",
  minWidth: 0,
  boxSizing: "border-box",
  padding: "48px var(--ss-space-32)",
  display: "flex",
  justifyContent: "center",
  alignItems: "flex-start",
  background: "var(--ss-color-scrim-admin)",
};
const WHO: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
};
const REASON: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-bubble-line-height)",
};
const FOOTER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  justifyContent: "flex-end",
  gap: "var(--ss-space-10)",
  paddingTop: "var(--ss-space-16)",
  borderTop: "var(--ss-border-hairline)",
};

export type ProblemScreenProps = {
  vm: ProblemVm;
  /** "Remind me in an hour". */
  onRemind?: () => void;
  /** "Sign in to the registrar". A plain left click only; a Cmd, Ctrl or Shift click opens the link in a new tab. */
  onFix?: (event: MouseEvent<HTMLElement>) => void;
};

export function ProblemScreen({ vm, onRemind, onFix }: ProblemScreenProps) {
  return (
    <div style={ROOT}>
      <AdminNav active="agents" counts={{ needs: vm.needsCount }} />
      <main style={BACKDROP}>
        <ModalSurface
          surface="admin"
          eyebrow={t("p6.agentProblem.eyebrow")}
          title={vm.headline}
        >
          <div style={WHO}>
            <AgentPortrait agent={vm.agent} size={56} decorative />
            <span style={REASON}>{vm.reason}</span>
          </div>
          <FactRows
            rows={[
              {
                id: "since",
                label: t("p6.agentProblem.since"),
                value: vm.since,
              },
              {
                id: "waiting",
                label: t("p6.agentProblem.waitingBecause"),
                value: vm.waitingBecause,
              },
              {
                id: "else",
                label: t("p6.agentProblem.everythingElse"),
                value: t(`p6.agentProblem.${vm.everythingElse}`),
              },
            ]}
          />
          <div style={FOOTER}>
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => onRemind?.()}
            >
              {t("p6.agentProblem.remind")}
            </Button>
            <Button
              size="admin-40"
              href="#connections"
              onClick={navigateClick("fix", (_id, event) => onFix?.(event))}
            >
              {t("p6.agentProblem.fix")}
            </Button>
          </div>
        </ModalSurface>
      </main>
    </div>
  );
}
