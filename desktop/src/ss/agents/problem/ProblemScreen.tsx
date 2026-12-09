import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminScrimShell,
  AgentPortrait,
  Button,
  ModalSurface,
  navigateClick,
  FactRows,
  Notice,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { useGuardedAction } from "../../shared/useGuardedAction.ts";
import type { ProblemVm } from "./ProblemScreen.vm.ts";

// admin/AgentProblem: "<Agent> has stopped", over the admin pages. A box on the modal backdrop colour: who stopped and why,
// since when, what waits because of it, that everything else runs on, and two buttons. Library parts and tokens only
// (scripts/ss-screen-rules.mjs).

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
  /** "Remind me in an hour". Return its promise to keep the button busy until it settles. */
  onRemind?: () => Promise<void> | void;
  /** "Sign in to the registrar". A plain left click only; a Cmd, Ctrl or Shift click opens the link in a new tab. */
  onFix?: (event: MouseEvent<HTMLElement>) => void;
};

export function ProblemScreen({ vm, onRemind, onFix }: ProblemScreenProps) {
  const remind = useGuardedAction(onRemind, "Remind");
  return (
    <AdminScrimShell
      minHeight={760}
      nav={<AdminNav active="agents" counts={{ needs: vm.needsCount }} />}
    >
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
        {remind.failed ? (
          <Notice surface="admin" tone="danger">
            {t("p6.agentProblem.actionFailed")}
          </Notice>
        ) : null}
        <div style={FOOTER}>
          <Button
            size="admin-34"
            variant="secondary"
            loading={remind.pending}
            onClick={() => remind.run()}
          >
            {t("p6.agentProblem.remind")}
          </Button>
          <Button
            size="admin-40"
            href={vm.fix.href}
            onClick={navigateClick("fix", (_id, event) => onFix?.(event))}
          >
            {vm.fix.label}
          </Button>
        </div>
      </ModalSurface>
    </AdminScrimShell>
  );
}
