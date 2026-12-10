import { t } from "@signal-story/i18n";
import {
  AgentPortrait,
  BrowserBanner,
  BrowserFrame,
  BrowserPage,
  Button,
  Card,
  HairlineRow,
  FactRows,
  CardHead,
  Notice,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { BrowserShell } from "../BrowserShell.tsx";
import { useGuardedAction } from "../../shared/useGuardedAction.ts";
import type { HandoffVm } from "./HandoffScreen.vm.ts";

// admin/BrowserHandoff: "Your turn". The agent's tab is handed to the person, with what the agent sees while they type (nothing),
// that no picture of the step is kept, what waits behind it, and the other things that hand the tab over. Library parts and
// tokens only (scripts/ss-screen-rules.mjs).

const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN: CSSProperties = {
  flex: "3 1 520px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE: CSSProperties = {
  flex: "1 1 300px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const BUTTONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const PICTURE: CSSProperties = {
  alignSelf: "center",
  boxSizing: "content-box",
  width: "100%",
  maxWidth: "22.5rem",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-14)",
  padding: "var(--ss-space-24) 0",
};
const PICTURE_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  fontWeight: "var(--ss-type-title-md-weight)",
};
const PICTURE_BODY: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  // The board sets a 21px line, which no type token has: one line, centred in a 21px box, is the same picture.
  display: "flex",
  alignItems: "center",
  minHeight: 21,
  color: "var(--ss-color-muted)",
};
const PICTURE_FIELD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  height: "2.75rem",
  padding: "0 var(--ss-space-12)",
  borderRadius: "var(--ss-radius-10)",
  border: "var(--ss-border-choice-selected)",
  fontSize: "var(--ss-type-admin-body-size)",
  color: "var(--ss-color-muted)",
};
const PICTURE_NEXT: CSSProperties = {
  alignSelf: "flex-end",
  display: "inline-flex",
  alignItems: "center",
  height: "2.5rem",
  padding: "0 22px",
  borderRadius: "var(--ss-radius-10)",
  background: "var(--ss-color-ink)",
  color: "var(--ss-color-surface)",
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
};
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };

export type HandoffScreenProps = {
  vm: HandoffVm;
  /** "Hand back to <agent>": the person is done and the agent takes the tab again. Return its promise to keep the button busy until it settles, so a double click hands back once. */
  onHandBack?: () => Promise<void> | void;
  /** "Remind me in an hour". Return its promise to keep the button busy until it settles. */
  onRemind?: () => Promise<void> | void;
};

export function HandoffScreen({
  vm,
  onHandBack,
  onRemind,
}: HandoffScreenProps) {
  const agent = t(`status.agents.${vm.agent}`);
  const handBack = useGuardedAction(onHandBack, "Hand back");
  const remind = useGuardedAction(onRemind, "Remind");
  const { page } = vm;
  return (
    <BrowserShell needsCount={vm.needsCount} tabs={vm.tabs} active="now">
      {handBack.failed || remind.failed ? (
        <Notice surface="admin" tone="danger">
          {t("p6.browserHandoff.actionFailed")}
        </Notice>
      ) : null}
      <div style={COLUMNS}>
        <div style={MAIN}>
          <BrowserFrame
            url={vm.host}
            banner={
              <BrowserBanner
                tone="dark"
                portrait={
                  <AgentPortrait agent={vm.agent} size={28} decorative />
                }
                actions={
                  <Button
                    size="admin-40"
                    loading={handBack.pending}
                    onClick={() => handBack.run()}
                  >
                    {t("p6.browserHandoff.handBack", { agent })}
                  </Button>
                }
              >
                {t("p6.browserHandoff.yourTurn", { agent })}
              </BrowserBanner>
            }
          >
            <BrowserPage>
              {/* A picture of the page, not the page: one image for assistive technology, nothing in it to tab to. */}
              <div
                role="img"
                aria-label={t("p6.browserHandoff.pictureLabel", {
                  host: vm.host,
                })}
                style={PICTURE}
              >
                <span style={PICTURE_TITLE}>{page.title}</span>
                <span style={PICTURE_BODY}>{page.body}</span>
                <span style={PICTURE_FIELD}>{page.field}</span>
                <span style={PICTURE_NEXT}>{page.next}</span>
              </div>
            </BrowserPage>
          </BrowserFrame>
        </div>
        <div style={SIDE}>
          <Card>
            <CardHead eyebrow={t("p6.browserHandoff.needsYou")}>
              {vm.needs}
            </CardHead>
            <FactRows
              rows={[
                {
                  id: "type",
                  label: t("p6.browserHandoff.whileYouType"),
                  value: t(
                    `p6.browserHandoff.agentSees.${vm.whileYouType.agentSees}`,
                    { agent },
                  ),
                },
                {
                  id: "pictures",
                  label: t("p6.browserHandoff.pictures"),
                  value: t(`p6.browserHandoff.picturesState.${vm.pictures}`),
                },
                {
                  id: "waiting",
                  label: t("p6.browserHandoff.waiting"),
                  value: `${vm.waiting.count} ${vm.waiting.label}`,
                },
              ]}
            />
            <div style={BUTTONS}>
              <Button
                size="admin-34"
                variant="secondary"
                loading={remind.pending}
                onClick={() => remind.run()}
              >
                {t("p6.browserHandoff.remind")}
              </Button>
            </div>
          </Card>
          <Card title={t("p6.browserHandoff.alsoHandsOver")}>
            <ul style={LIST}>
              {vm.alsoHandsOver.map((label, index) => (
                <HairlineRow
                  as="li"
                  key={label}
                  surface="admin"
                  ruled={index < vm.alsoHandsOver.length - 1}
                >
                  <span style={MUTED}>{label}</span>
                </HairlineRow>
              ))}
            </ul>
          </Card>
        </div>
      </div>
    </BrowserShell>
  );
}
