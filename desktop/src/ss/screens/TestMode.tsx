import { t } from "@signal-story/i18n";
import { Button, Card, HairlineRow, Modal, Switch } from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import type { TestModeVm } from "./TestMode.vm.ts";

// Test mode panel: the "Test mode is off" banner and the Test mode block of admin/AgentsControl (Agents: budgets and
// schedules). Only these two pieces are built here; the rest of that board is Phase 6. Every piece is a library
// component (Button, Card, HairlineRow, Switch, Modal); the arrangement below is layout only, from tokens and literal
// layout sizes. The two pieces carry `data-crop` so the pixel check can compare each with its crop of the board.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

// The board draws the block as a column of the agents page, 370.67 wide; it snaps to 371 on the pixel grid.
const BLOCK: CSSProperties = { width: 371 };
const ROOT: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "var(--ss-space-20)",
  background: "var(--ss-color-page)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const ROWS: CSSProperties = { display: "flex", flexDirection: "column" };
// The board's row label is 15 over 600 (the admin "item" role) and takes the room the switch leaves.
const LABEL: CSSProperties = {
  flex: "1 1 260px",
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)" as CSSProperties["fontWeight"],
};
const BODY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-admin-body-size)",
};

/** What the owner is asked to confirm: the global switch, or one agent's. */
type Asking = { kind: "global" } | { kind: "agent"; id: string };

export type TestModeScreenProps = {
  vm: TestModeVm;
  /** The global switch changed. Turning it on calls this at once; turning it off calls it after the owner confirms. */
  onChange?: (on: boolean) => void;
  /** One agent's switch changed (same rule: off asks first). */
  onAgentChange?: (id: string, on: boolean) => void;
};

/** The banner: a link to the Test mode block that says whether test mode is on. */
export function TestModeBanner({ on }: { on: boolean }) {
  return (
    <div data-crop="banner">
      <Button
        size="admin-34"
        variant={on ? "primary" : "secondary"}
        href="#test-mode"
      >
        {on ? t("testMode.banner.on") : t("testMode.banner.off")}
      </Button>
    </div>
  );
}

export type TestModeBlockProps = TestModeScreenProps & {
  /** Fill the column it sits in. Without it the block is the crop's fixed 371 wide. */
  fill?: boolean;
};

/**
 * The Test mode block with its confirmation dialog. `TestModeScreen` draws it under the banner; the Agents budgets screen
 * draws it in its third column and passes `fill`, so the one block is never rebuilt.
 */
export function TestModeBlock({
  vm,
  onChange,
  onAgentChange,
  fill = false,
}: TestModeBlockProps) {
  const [asking, setAsking] = useState<Asking | null>(null);
  const agents = vm.agents ?? [];
  const askedAgent =
    asking?.kind === "agent"
      ? agents.find((agent) => agent.id === asking.id)
      : undefined;

  // The question is derived from the current VM, never kept past it: if the switch it is about has already turned off
  // (or its agent left the list) while the dialog was open, the dialog closes and nothing is emitted for it.
  const stillAsked =
    asking?.kind === "global" ? vm.global : (askedAgent?.testMode ?? false);

  // Forget a question that no longer applies, so it cannot come back if the switch turns on again later.
  if (asking !== null && !stillAsked) setAsking(null);

  const confirm = () => {
    if (asking?.kind === "global") onChange?.(false);
    else if (asking?.kind === "agent") onAgentChange?.(asking.id, false);
    setAsking(null);
  };

  return (
    <>
      <div id="test-mode" data-crop="testMode" style={fill ? undefined : BLOCK}>
        <Card title={t("testMode.block.title")}>
          <div style={ROWS}>
            <HairlineRow surface="admin" wrap>
              <span style={LABEL}>{t("testMode.block.lead")}</span>
              <Switch
                surface="admin"
                checked={vm.global}
                label={t("testMode.block.switch")}
                onChange={(on) =>
                  on ? onChange?.(true) : setAsking({ kind: "global" })
                }
              />
            </HairlineRow>
            <HairlineRow surface="admin" wrap>
              <span style={LABEL}>{t("testMode.block.detail")}</span>
            </HairlineRow>
            {agents.map((agent) => (
              <HairlineRow key={agent.id} surface="admin" wrap>
                <span style={LABEL}>{agent.name}</span>
                <Switch
                  surface="admin"
                  checked={agent.testMode}
                  label={t("testMode.agentSwitch", { name: agent.name })}
                  onChange={(on) =>
                    on
                      ? onAgentChange?.(agent.id, true)
                      : setAsking({ kind: "agent", id: agent.id })
                  }
                />
              </HairlineRow>
            ))}
          </div>
        </Card>
      </div>
      <Modal
        open={asking !== null}
        onClose={() => setAsking(null)}
        title={
          askedAgent
            ? t("testMode.confirmAgent.title", { name: askedAgent.name })
            : t("testMode.confirm.title")
        }
        footer={
          <>
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => setAsking(null)}
            >
              {t("testMode.confirm.keep")}
            </Button>
            <Button size="admin-34" onClick={confirm}>
              {t("testMode.confirm.turnOff")}
            </Button>
          </>
        }
      >
        <p style={BODY}>
          {askedAgent
            ? t(
                vm.global
                  ? "testMode.confirmAgent.bodyGlobalOn"
                  : "testMode.confirmAgent.body",
                { name: askedAgent.name },
              )
            : t("testMode.confirm.body")}
        </p>
      </Modal>
    </>
  );
}

export function TestModeScreen({
  vm,
  onChange,
  onAgentChange,
}: TestModeScreenProps) {
  return (
    <div style={ROOT}>
      <TestModeBanner on={vm.global} />
      <TestModeBlock
        vm={vm}
        onChange={onChange}
        onAgentChange={onAgentChange}
      />
    </div>
  );
}
