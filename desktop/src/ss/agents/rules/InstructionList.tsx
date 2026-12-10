import { t } from "@signal-story/i18n";
import {
  Button,
  Card,
  FieldMessage,
  HairlineRow,
  isPlainLeftClick,
  TextLink,
  VisuallyHidden,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { InstructionEditor } from "./InstructionEditor.tsx";

// The Instructions card: the agent's rules in words, each with an Edit link, a "Version" button and "Add an instruction".
// Edit and Add open one inline editor (InstructionEditor). Only one editor is open at a time: while it is, another Edit or Add
// brings the person back to it instead of taking it away, so an edit in progress is never lost.

const ACTIONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
// The wrapper that lets the Add button take focus back after the editor closes, without changing the layout around it.
const CONTENTS: CSSProperties = { display: "contents" };
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
};
const PROBLEM: CSSProperties = { display: "block" };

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
  const [requested, setRequested] = useState<Target | null>(null);
  // Where focus goes when an editor closes: an instruction's id, or "add".
  const [returnTo, setReturnTo] = useState<{ key: string | null } | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const addWrap = useRef<HTMLSpanElement>(null);

  // An editor for an instruction that is no longer on the page is not drawn (a new model came in), and is let go below.
  const editing =
    requested?.kind === "edit" &&
    !instructions.some((item) => item.id === requested.id)
      ? null
      : requested;
  useEffect(() => {
    if (requested !== null && editing === null) setRequested(null);
  }, [requested, editing]);

  // Back to the link or button that opened the editor, once it has closed.
  useEffect(() => {
    if (returnTo === null) return;
    const key = returnTo.key;
    setReturnTo(null);
    if (key === null) return;
    const target =
      key === "add"
        ? addWrap.current?.querySelector("button")
        : Array.from(root.current?.querySelectorAll("a") ?? []).find(
            (link) => link.getAttribute("href") === `#instruction/${key}`,
          );
    target?.focus();
  }, [returnTo]);

  const focusEditor = () =>
    root.current?.querySelector<HTMLTextAreaElement>("textarea")?.focus();
  const open = (target: Target) => {
    if (editing !== null) {
      focusEditor();
      return;
    }
    setRequested(target);
  };
  const close = (key: string, refocus: boolean) => {
    setRequested(null);
    setReturnTo({ key: refocus ? key : null });
  };

  const editorFor = (target: Target, original: string) => (
    <InstructionEditor
      // A new editor for each target, so its text starts from that instruction.
      key={target.kind === "edit" ? target.id : "add"}
      original={original}
      adding={target.kind === "add"}
      label={
        target.kind === "add"
          ? t("p6.agentRules.editor.addLabel")
          : t("p6.agentRules.editor.editLabel", { text: original })
      }
      onSend={(text) =>
        target.kind === "add" ? onAdd(text) : onEdit(target.id, text)
      }
      onClose={(refocus) =>
        close(target.kind === "add" ? "add" : target.id, refocus)
      }
    />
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
              onClick={() => open({ kind: "add" })}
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
            return <div key={item.id}>{editorFor(editing, item.text)}</div>;
          }
          const problem = fieldError(item.id);
          return (
            <HairlineRow key={item.id} surface="admin" align="start" gap={12}>
              <span style={TEXT}>
                {item.text}
                {problem === undefined ? null : (
                  <span style={PROBLEM}>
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
        {editing?.kind === "add" ? editorFor(editing, "") : null}
      </div>
    </Card>
  );
}
