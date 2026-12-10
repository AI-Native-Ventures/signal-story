import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AgentChip,
  Button,
  ChoicePill,
  ModalSurface,
  SettingRow,
  Switch,
  TextField,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type FormEvent,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { useSyncedState } from "../../screens/useSyncedState.ts";
import {
  type AgentSlug,
  type NewChannelDraft,
  type NewChannelError,
  type NewChannelVm,
  type PostWhen,
  type TellMe,
  agentOrder,
  slugOf,
  toDraft,
} from "./NewChannelScreen.vm.ts";

// admin/ChannelNew: the nav beside a page that is the modal backdrop colour, with the "New channel" box on it. The box is
// the library's admin ModalSurface inside a form, so Enter in a field makes the channel; the backdrop page and the form
// rows are drawn here from tokens and the board's layout sizes. The agents are the library's AgentChip.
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
const BOX_WIDTH = 680;
const FORM: CSSProperties = { width: "100%", maxWidth: BOX_WIDTH, margin: 0 };
const BOX: CSSProperties = { maxWidth: BOX_WIDTH };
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
   * can be sent again); with no promise the button is free at once, so update the VM before you resolve. A name with no
   * letters or digits (so no address) is never handed over.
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
  const [triedBlank, setTriedBlank] = useState(false);
  // Counts the refused submits: each one moves focus to the Name field once the error is drawn.
  const [refusals, setRefusals] = useState(0);
  const [sending, setSending] = useState(false);
  // True from the send until it settles. A ref, so a second submit in the same tick (before a render) is stopped too.
  const inFlight = useRef(false);
  const nameBox = useRef<HTMLDivElement>(null);
  const agentsId = useId();
  const postId = useId();
  const tellId = useId();

  // A name is blank when it has no address: empty, spaces, "!!!", "---", an emoji. That is caught here. The VM's own
  // error (a name taken) is about the name it came with: once the name changes it no longer applies.
  const blank = slugOf(name) === "";
  const error: NewChannelError | undefined =
    triedBlank && blank
      ? "name_empty"
      : name === vm.name
        ? vm.error
        : undefined;

  // The error is in the page by the time this runs, so the field is announced with it (aria-invalid, aria-describedby). It runs once per refused submit, not on every keystroke.
  useEffect(() => {
    if (refusals > 0) nameBox.current?.querySelector("input")?.focus();
  }, [refusals]);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    // Enter in a field submits the form without going through the busy button, so the lock is checked here.
    if (inFlight.current) return;
    if (blank) {
      setTriedBlank(true);
      setRefusals((count) => count + 1);
      return;
    }
    const result = onSubmit?.(
      toDraft({ name, purpose, agents, postWhen, tellMe }),
    );
    if (result && typeof result.then === "function") {
      inFlight.current = true;
      setSending(true);
      const settle = () => {
        inFlight.current = false;
        setSending(false);
      };
      result.then(settle, settle);
    }
  }

  return (
    <div style={ROOT}>
      <AdminNav active="channels" counts={{ needs: vm.needsCount }} />
      <main style={BACKDROP}>
        <form style={FORM} onSubmit={submit} noValidate>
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
                <Button size="admin-40" type="submit" loading={sending}>
                  {t("p6.channelNew.submit")}
                </Button>
              </>
            }
          >
            <div style={ROW}>
              <div style={CELL} ref={nameBox}>
                <TextField
                  label={t("p6.channelNew.name")}
                  value={name}
                  onChange={(next) => {
                    // The empty-name error comes back only on a new refused submit.
                    setTriedBlank(false);
                    setName(next);
                  }}
                  error={error ? t(ERROR_KEY[error]) : undefined}
                />
              </div>
              <div style={CELL}>
                <TextField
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
                  <AgentChip
                    key={slug}
                    agent={slug}
                    selected={agents[slug]}
                    onChange={(on) =>
                      setAgents((current) => ({ ...current, [slug]: on }))
                    }
                  >
                    {t(`status.agents.${slug}`)}
                  </AgentChip>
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
        </form>
      </main>
    </div>
  );
}
