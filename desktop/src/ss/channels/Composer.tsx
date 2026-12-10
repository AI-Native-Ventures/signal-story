import { t } from "@signal-story/i18n";
import { Button, TextField } from "@signal-story/ui";
import { type CSSProperties, type FormEvent, useId, useState } from "react";

// The message box under a feed or a thread: one line and Send. Enter and the Send button do the same thing: hand the
// trimmed text to `onSend` and empty the box. An empty line is never sent.

const ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-10)",
  alignItems: "center",
};
const GROW: CSSProperties = { flex: 1, minWidth: 0 };
// The board writes the field's name as a label parked far off to the left; it is the field's accessible name here too.
const OFF_SCREEN: CSSProperties = {
  position: "absolute",
  left: -9999,
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};

export type ComposerProps = {
  placeholder: string;
  onSend?: (text: string) => void;
};

export function Composer({ placeholder, onSend }: ComposerProps) {
  const [text, setText] = useState("");
  const fieldId = useId();
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const line = text.trim();
    if (line === "") return;
    onSend?.(line);
    setText("");
  }
  return (
    <form style={ROW} onSubmit={submit}>
      <div style={GROW}>
        <label htmlFor={fieldId} style={OFF_SCREEN}>
          {t("p6.channels.composer.label")}
        </label>
        <TextField
          id={fieldId}
          placeholder={placeholder}
          value={text}
          onChange={setText}
        />
      </div>
      <Button size="admin-40" type="submit">
        {t("p6.channels.composer.send")}
      </Button>
    </form>
  );
}
