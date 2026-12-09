import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AgentPortrait,
  Button,
  ChoicePill,
  ModalSurface,
  SettingRow,
  Switch,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import { useSyncedState } from "../../screens/useSyncedState.ts";
import {
  type AgentSlug,
  type NewChannelDraft,
  type NewChannelError,
  type NewChannelVm,
  type PostWhen,
  type TellMe,
  agentOrder,
  toDraft,
} from "./NewChannelScreen.vm.ts";

// admin/ChannelNew: the nav beside a page that is the modal backdrop colour, with the "New channel" box on it. The box is
// the library's admin ModalSurface; the backdrop page and the agent chips (a portrait and a name, ink ring when on) are
// drawn here from tokens and the board's layout sizes, because the library has no agent chip.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow.

const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: 900,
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
// This board's box is 680 wide at most; the library's modal stops at 620 (the New campaign board).
const BOX: CSSProperties = { maxWidth: 680 };
const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-14)",
};
const CELL: CSSProperties = { flex: "1 1 240px", minWidth: 0 };
const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const WRAP: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const CHIP: CSSProperties = {
  display: "inline-flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
  height: 40,
  // The board's chip is a span: its 40 is the content, the ring is drawn outside it (a button defaults to border-box).
  boxSizing: "content-box",
  padding: "0 var(--ss-space-12) 0 var(--ss-space-6)",
  borderRadius: "var(--ss-radius-20)",
  background: "var(--ss-color-surface)",
  fontFamily: "var(--ss-font-text)",
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
  cursor: "pointer",
};
const CHIP_ON: CSSProperties = {
  ...CHIP,
  border: "2px solid var(--ss-color-ink)",
  color: "var(--ss-color-ink)",
};
const CHIP_OFF: CSSProperties = {
  ...CHIP,
  border: "var(--ss-border-hairline)",
  color: "var(--ss-color-muted)",
};

const POST_WHEN: readonly (keyof PostWhen)[] = [
  "start",
  "needsPerson",
  "finished",
];
const TELL_ME: readonly { value: TellMe; key: string }[] = [
  { value: "named", key: "p6.channelNew.tellMe.named" },
  { value: "every_thread", key: "p6.channelNew.tellMe.everyThread" },
  { value: "never", key: "p6.channelNew.tellMe.never" },
];

const sameJson = (a: unknown, b: unknown) =>
  JSON.stringify(a) === JSON.stringify(b);

const ERROR_KEY: Record<NewChannelError, string> = {
  name_empty: "p6.channelNew.errors.nameEmpty",
  name_taken: "p6.channelNew.errors.nameTaken",
};

export type NewChannelScreenProps = {
  vm: NewChannelVm;
  /**
   * "Make the channel". Return a promise to keep the button busy until it settles (a rejected one frees it, so the form
   * can be sent again); with no promise the button is free at once. An empty name is never handed over.
   */
  onSubmit?: (draft: NewChannelDraft) => Promise<void> | void;
};

export function NewChannelScreen({ vm, onSubmit }: NewChannelScreenProps) {
  // Every field starts from the view model and follows it when it changes (useSyncedState).
  const [name, setName] = useSyncedState(vm.name);
  const [purpose, setPurpose] = useSyncedState(vm.purpose);
  const [agents, setAgents] = useSyncedState(vm.agents, sameJson);
  const [postWhen, setPostWhen] = useSyncedState(vm.postWhen, sameJson);
  const [tellMe, setTellMe] = useSyncedState(vm.tellMe);
  const [triedEmpty, setTriedEmpty] = useState(false);
  const [sending, setSending] = useState(false);
  const agentsId = useId();
  const postId = useId();
  const tellId = useId();
  const purposeId = useId();

  // An empty name is caught here. The VM's own error (a name taken) is about the name it came with: once the name
  // changes it no longer applies.
  const error: NewChannelError | undefined =
    triedEmpty && name.trim() === ""
      ? "name_empty"
      : name === vm.name
        ? vm.error
        : undefined;

  function submit() {
    if (name.trim() === "") {
      setTriedEmpty(true);
      return;
    }
    const result = onSubmit?.(
      toDraft({ name, purpose, agents, postWhen, tellMe }),
    );
    if (result && typeof result.then === "function") {
      setSending(true);
      result.then(
        () => setSending(false),
        () => setSending(false),
      );
    }
  }

  return (
    <div style={ROOT}>
      <AdminNav active="channels" counts={{ needs: vm.needsCount }} />
      <main style={BACKDROP}>
        <ModalSurface
          surface="admin"
          style={BOX}
          eyebrow={t("p6.channelNew.eyebrow")}
          title={t("p6.channelNew.title")}
          footer={
            <>
              <Button size="admin-34" variant="secondary" href="#channels">
                {t("p6.channelNew.cancel")}
              </Button>
              <Button size="admin-40" loading={sending} onClick={submit}>
                {t("p6.channelNew.submit")}
              </Button>
            </>
          }
        >
          <div style={ROW}>
            <div style={CELL}>
              <TextField
                label={t("p6.channelNew.name")}
                value={name}
                onChange={setName}
                error={error ? t(ERROR_KEY[error]) : undefined}
              />
            </div>
            <div style={CELL}>
              {/* The purpose is a field like the name: TextField draws the label and the box the same way. */}
              <TextField
                id={purposeId}
                label={t("p6.channelNew.purpose")}
                value={purpose}
                onChange={setPurpose}
              />
            </div>
          </div>
          {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
          <div style={GROUP} role="group" aria-labelledby={agentsId}>
            <span id={agentsId} style={LABEL}>
              {t("p6.channelNew.agents")}
            </span>
            <div style={WRAP}>
              {agentOrder({ agents }).map((slug: AgentSlug) => (
                <button
                  key={slug}
                  type="button"
                  aria-pressed={agents[slug]}
                  style={agents[slug] ? CHIP_ON : CHIP_OFF}
                  onClick={() =>
                    setAgents((current) => ({
                      ...current,
                      [slug]: !current[slug],
                    }))
                  }
                >
                  <AgentPortrait agent={slug} size={28} decorative />
                  {t(`status.agents.${slug}`)}
                </button>
              ))}
            </div>
          </div>
          {/* biome-ignore lint/a11y/useSemanticElements: a group of switch rows, not a form group */}
          <div style={GROUP} role="group" aria-labelledby={postId}>
            <span id={postId} style={LABEL}>
              {t("p6.channelNew.postWhen.label")}
            </span>
            <div style={LIST}>
              {POST_WHEN.map((key) => (
                <SettingRow
                  key={key}
                  labelId={`${postId}-${key}`}
                  label={t(`p6.channelNew.postWhen.${key}`)}
                >
                  <Switch
                    surface="admin"
                    checked={postWhen[key]}
                    onChange={(on) =>
                      setPostWhen((current) => ({ ...current, [key]: on }))
                    }
                    labelledBy={`${postId}-${key}`}
                  />
                </SettingRow>
              ))}
            </div>
          </div>
          {/* biome-ignore lint/a11y/useSemanticElements: a row of choice pills, not a form group */}
          <div style={GROUP} role="group" aria-labelledby={tellId}>
            <span id={tellId} style={LABEL}>
              {t("p6.channelNew.tellMe.label")}
            </span>
            <div style={WRAP}>
              {TELL_ME.map((option) => (
                <ChoicePill
                  key={option.value}
                  surface="admin"
                  selected={tellMe === option.value}
                  onChange={(on) => {
                    // One of the three is always picked: pressing the picked one keeps it.
                    if (on) setTellMe(option.value);
                  }}
                >
                  {t(option.key)}
                </ChoicePill>
              ))}
            </div>
          </div>
        </ModalSurface>
      </main>
    </div>
  );
}
