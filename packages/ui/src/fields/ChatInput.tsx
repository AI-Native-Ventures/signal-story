import type { KeyboardEvent } from "react";
import type { PreviewState } from "./FieldShell.tsx";

export type ChatInputProps = {
  /** Accessible name, for example "Your message". */
  ariaLabel: string;
  value: string;
  onChange: (value: string) => void;
  /** Called with the text when Enter is pressed (not while an input method is composing). */
  onSubmit?: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  /** `medium` is the entrepreneur chat look (16/500). The client chat is 16/400. */
  weight?: "regular" | "medium";
  id?: string;
  previewState?: PreviewState;
};

/** The chat composer input. It fills the row beside the send button, which belongs to the composer. */
export function ChatInput({
  ariaLabel,
  value,
  onChange,
  onSubmit,
  placeholder,
  disabled,
  weight = "regular",
  id,
  previewState,
}: ChatInputProps) {
  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Enter" && !event.nativeEvent.isComposing && onSubmit) {
      event.preventDefault();
      onSubmit(value);
    }
  }
  return (
    <input
      id={id}
      className="ss-chat-input"
      data-weight={weight}
      type="text"
      value={value}
      placeholder={placeholder}
      disabled={disabled}
      aria-label={ariaLabel}
      enterKeyHint="send"
      data-preview={previewState}
      onChange={(event) => onChange(event.target.value)}
      onKeyDown={onKeyDown}
    />
  );
}
