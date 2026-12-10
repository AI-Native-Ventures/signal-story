import { t } from "@signal-story/i18n";
import { Button, TextArea } from "@signal-story/ui";
import {
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { useCommittedValue } from "../../shared/useCommittedValue.ts";
import { INSTRUCTION_MAX } from "./RulesScreen.vm.ts";

// The inline editor for one instruction (an edit, or a new one): the library text area with Cancel and Done. What is typed is
// kept until it is committed. Enter, Done or leaving the field commit it; Escape or Cancel throw it away. A commit that is
// refused (empty, or over 500 characters) keeps the editor open with the text and says why. The commit itself (send the new
// text only when it differs from the saved one) is the shared useCommittedValue.

const EDITOR: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
  padding: "var(--ss-space-10) 0",
  borderBottom: "1px solid var(--ss-color-hairline)",
};
const BUTTONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};

type Commit = "enter" | "done" | "blur";

export type InstructionEditorProps = {
  /** The saved words ("" for a new instruction). A commit of other words is sent; the same words are not. */
  original: string;
  /** The field's accessible name. */
  label: string;
  /** A new instruction: leaving the field empty just closes it. */
  adding: boolean;
  /** The words were committed (trimmed, never empty, at most 500 characters, different from `original`). */
  onSend: (text: string) => void;
  /** The editor is done, with or without a commit. `refocus`: the person is still here, so focus goes back to where they were. */
  onClose: (refocus: boolean) => void;
};

/** Valid words, trimmed; undefined when empty or too long. */
function parseWords(text: string): string | undefined {
  const trimmed = text.trim();
  if (trimmed.length === 0 || text.length > INSTRUCTION_MAX) return undefined;
  return trimmed;
}

export function InstructionEditor({
  original,
  label,
  adding,
  onSend,
  onClose,
}: InstructionEditorProps) {
  const root = useRef<HTMLDivElement>(null);
  // True while a primary-button press that began inside the editor is down: the field then loses focus to the button being pressed
  // (or to nothing, in engines that do not focus a button on click), and that is not the person leaving the editor.
  const pressing = useRef(false);
  // The editor has been closed: a late blur must not commit again.
  const finished = useRef(false);
  const [emptyRefused, setEmptyRefused] = useState(false);
  const committed = useCommittedValue<string>({
    value: original,
    toText: (value) => value,
    parse: parseWords,
    onSend,
  });
  const { text, setText } = committed;

  // Focus the field when the editor opens. The press flag is let go by anything that ends or abandons a press: the button coming
  // up, the pointer being cancelled, a context menu opening (its mouseup never reaches the page), the window losing focus.
  useEffect(() => {
    root.current?.querySelector("textarea")?.focus();
    const release = () => {
      pressing.current = false;
    };
    const events = ["mouseup", "pointerup", "pointercancel", "contextmenu"];
    for (const name of events) document.addEventListener(name, release, true);
    window.addEventListener("blur", release);
    return () => {
      for (const name of events)
        document.removeEventListener(name, release, true);
      window.removeEventListener("blur", release);
    };
  }, []);

  const tooLong = text.length > INSTRUCTION_MAX;
  const error = tooLong
    ? t("p6.agentRules.editor.tooLong")
    : emptyRefused && text.trim().length === 0
      ? t("p6.agentRules.editor.empty")
      : undefined;

  const finish = (refocus: boolean) => {
    finished.current = true;
    onClose(refocus);
  };
  const commit = (source: Commit) => {
    if (finished.current) return;
    if (adding && text.trim().length === 0 && source === "blur") {
      finish(false);
      return;
    }
    if (parseWords(text) === undefined) {
      // Refused: the editor stays with its text. Blur leaves focus where the person put it.
      setEmptyRefused(true);
      if (source !== "blur") root.current?.querySelector("textarea")?.focus();
      return;
    }
    committed.commit(text);
    finish(source !== "blur");
  };
  const cancel = () => {
    if (finished.current) return;
    committed.cancel();
    finish(true);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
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
    // Focus moving to Cancel or Done by keyboard stays in the editor; so does a press that began inside it, whatever the
    // engine says the next focus is. Cancel and Done act from their own clicks, never from this blur.
    if (pressing.current) return;
    if (next !== null && root.current?.contains(next)) return;
    commit("blur");
  };

  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: keys, blur and the press are caught here for the field and buttons inside
    <div
      ref={root}
      style={EDITOR}
      onKeyDown={onKeyDown}
      onBlur={onBlur}
      onMouseDownCapture={(event) => {
        // Only the primary button is a press that ends in a click; a right-click's mouseup can be lost to its menu.
        if (event.button === 0) pressing.current = true;
      }}
    >
      <TextArea
        ariaLabel={label}
        value={text}
        error={error}
        onChange={(value) => setText(value)}
      />
      <div style={BUTTONS}>
        <Button size="admin-34" variant="secondary" onClick={cancel}>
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
}
