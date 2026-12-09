import { t } from "@signal-story/i18n";
import {
  Button,
  Card,
  FieldMessage,
  HairlineRow,
  isPlainLeftClick,
  TextArea,
  TextLink,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import { INSTRUCTION_MAX } from "./RulesScreen.vm.ts";

// The Instructions card: the agent's rules in words, each with an Edit link, a "Version" button and "Add an instruction".
// Edit and Add open one inline editor (the library text area, 500 characters at most). The editor keeps what is typed until it
// is committed: Enter, Done or leaving the field commit it, Escape or Cancel throw it away. A commit that is refused (too
// long, or empty) keeps the editor open with its text and says why; it never closes on a bad value.

const ACTIONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
// The wrappers that let a button take focus back after the editor closes, without changing the layout around it.
const CONTENTS: CSSProperties = { display: "contents" };
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
};
const EDITOR: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
  padding: "var(--ss-space-10) 0",
  borderBottom: "1px solid var(--ss-color-hairline)",
};
const EDITOR_BUTTONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};

type Target = { kind: "edit"; id: string } | { kind: "add" };

export type InstructionListProps = {
  agentId: string;
  version: number;
  instructions: readonly { id: string; text: string }[];
  /** The words under an instruction that has something wrong with it, or none. */
  fieldError: (id: string) => string | undefined;
  /** An edited instruction was committed with its new text. */
  onEdit: (id: string, text: string) => void;
  /** A new instruction was committed. */
  onAdd: (text: string) => void;
  /** The Version button was pressed. */
  onVersions?: () => void;
};

export function InstructionList({
  agentId,
  version,
  instructions,
  fieldError,
  onEdit,
  onAdd,
  onVersions,
}: InstructionListProps) {
  const [editing, setEditing] = useState<Target | null>(null);
  const [text, setText] = useState("");
  const [emptyRefused, setEmptyRefused] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLDivElement>(null);
  const addWrap = useRef<HTMLSpanElement>(null);
  // True from the moment an editor is closed until the next opens: a blur that follows a commit must not commit again.
  const settled = useRef(true);
  // Where focus goes when the editor closes: an instruction's id, or "add".
  const returnTo = useRef<string | null>(null);
  const [opened, setOpened] = useState(0);
  const [closed, setClosed] = useState(0);

  // An editor for an instruction that is no longer on the page closes (a new model came in).
  if (
    editing?.kind === "edit" &&
    !instructions.some((item) => item.id === editing.id)
  ) {
    setEditing(null);
    settled.current = true;
  }

  // Focus: into the field when an editor opens, back to the link or button that opened it when it closes.
  // biome-ignore lint/correctness/useExhaustiveDependencies: the counters are the triggers
  useEffect(() => {
    editor.current?.querySelector("textarea")?.focus();
  }, [opened]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the counters are the triggers
  useEffect(() => {
    const key = returnTo.current;
    if (key === null) return;
    returnTo.current = null;
    const target =
      key === "add"
        ? addWrap.current?.querySelector("button")
        : Array.from(
            root.current?.querySelectorAll<HTMLAnchorElement>("a") ?? [],
          ).find((link) => link.getAttribute("href") === `#instruction/${key}`);
    target?.focus();
  }, [closed]);

  const original =
    editing?.kind === "edit"
      ? (instructions.find((item) => item.id === editing.id)?.text ?? "")
      : "";
  const tooLong = text.length > INSTRUCTION_MAX;
  const empty = emptyRefused && text.trim().length === 0;
  const error = tooLong
    ? t("p6.agentRules.editor.tooLong")
    : empty
      ? t("p6.agentRules.editor.empty")
      : undefined;

  const close = (focusKey: string | null) => {
    settled.current = true;
    returnTo.current = focusKey;
    setEditing(null);
    setEmptyRefused(false);
    setClosed((n) => n + 1);
  };
  const focusField = () => editor.current?.querySelector("textarea")?.focus();

  /** Commits what is typed. False when it was refused (the editor stays open). */
  const commit = (source: "enter" | "done" | "blur" | "switch"): boolean => {
    if (editing === null || settled.current) return true;
    const value = text.trim();
    const focusKey = editing.kind === "add" ? "add" : editing.id;
    if (editing.kind === "add" && value.length === 0 && source === "blur") {
      close(null);
      return true;
    }
    if (value.length === 0 || text.length > INSTRUCTION_MAX) {
      setEmptyRefused(true);
      if (source !== "blur") focusField();
      return false;
    }
    if (editing.kind === "add") onAdd(value);
    else if (value !== original) onEdit(editing.id, value);
    close(source === "blur" ? null : focusKey);
    return true;
  };

  const open = (target: Target) => {
    if (editing !== null && !commit("switch")) return;
    settled.current = false;
    setText(
      target.kind === "edit"
        ? (instructions.find((item) => item.id === target.id)?.text ?? "")
        : "",
    );
    setEmptyRefused(false);
    setEditing(target);
    setOpened((n) => n + 1);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close(editing?.kind === "edit" ? editing.id : "add");
      return;
    }
    // Enter in the field commits (Shift+Enter is a line break). On a button inside the editor it keeps its own meaning.
    if (
      event.key === "Enter" &&
      !event.shiftKey &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.nativeEvent.isComposing &&
      (event.target as HTMLElement).tagName === "TEXTAREA"
    ) {
      event.preventDefault();
      commit("enter");
    }
  };
  const onBlur = (event: FocusEvent<HTMLDivElement>) => {
    const next = event.relatedTarget as Node | null;
    // Focus moving to the Cancel or Done button stays in the editor.
    if (next !== null && editor.current?.contains(next)) return;
    commit("blur");
  };

  const editorRow = (label: string) => (
    // biome-ignore lint/a11y/noStaticElementInteractions: keys and blur are caught here for the field and buttons inside
    <div ref={editor} style={EDITOR} onKeyDown={onKeyDown} onBlur={onBlur}>
      <TextArea
        ariaLabel={label}
        value={text}
        error={error}
        onChange={setText}
      />
      <div style={EDITOR_BUTTONS}>
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => close(editing?.kind === "edit" ? editing.id : "add")}
        >
          {t("p6.agentRules.editor.cancel")}
        </Button>
        <Button
          size="admin-34"
          variant="primary"
          onClick={() => commit("done")}
        >
          {t("p6.agentRules.editor.done")}
        </Button>
      </div>
    </div>
  );

  return (
    <Card
      title={t("p6.agentRules.instructions.title")}
      action={
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            href={`#agent/${agentId}/history`}
            onClick={(event) => {
              if (!onVersions || !isPlainLeftClick(event)) return;
              event.preventDefault();
              onVersions();
            }}
          >
            {t("p6.agentRules.instructions.version", { n: version })}
          </Button>
          <span ref={addWrap} style={CONTENTS}>
            <Button
              size="admin-40"
              variant="primary"
              onClick={() => {
                if (editing?.kind === "add") focusField();
                else open({ kind: "add" });
              }}
            >
              {t("p6.agentRules.instructions.add")}
            </Button>
          </span>
        </div>
      }
    >
      <div ref={root} style={LIST}>
        {instructions.map((item) => {
          if (editing?.kind === "edit" && editing.id === item.id) {
            return (
              <div key={item.id}>
                {editorRow(
                  t("p6.agentRules.editor.editLabel", { text: item.text }),
                )}
              </div>
            );
          }
          const problem = fieldError(item.id);
          return (
            <HairlineRow key={item.id} surface="admin" align="start" gap={12}>
              <span style={TEXT}>
                {item.text}
                {problem === undefined ? null : (
                  <span style={{ display: "block" }}>
                    <FieldMessage id={`${item.id}-problem`}>
                      {problem}
                    </FieldMessage>
                  </span>
                )}
              </span>
              <TextLink
                href={`#instruction/${item.id}`}
                onClick={(event: MouseEvent<HTMLElement>) => {
                  if (!isPlainLeftClick(event)) return;
                  event.preventDefault();
                  open({ kind: "edit", id: item.id });
                }}
              >
                {t("p6.agentRules.instructions.edit")}
                <VisuallyHidden>{` ${item.text}`}</VisuallyHidden>
              </TextLink>
            </HairlineRow>
          );
        })}
        {editing?.kind === "add"
          ? editorRow(t("p6.agentRules.editor.addLabel"))
          : null}
      </div>
    </Card>
  );
}
