import { t } from "@signal-story/i18n";
import {
  type ClipboardEvent,
  type FocusEvent,
  type KeyboardEvent,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { CodeDigit, type CodeDigitStatus } from "./CodeDigit.tsx";
import { FieldMessage, useFieldIds } from "./FieldShell.tsx";

export type OtpFieldProps = {
  /** Number of boxes. Default 6. */
  length?: number;
  /** The code so far, digits only. Controlled when set. */
  value?: string;
  /** Starting code for an uncontrolled field. */
  defaultValue?: string;
  onChange?: (value: string) => void;
  /** Called with the full code as soon as the last box is filled. */
  onComplete?: (value: string) => void;
  /** `confirmed` draws green read-only boxes, `error` draws red boxes and needs `error` text. */
  status?: CodeDigitStatus;
  /** The message under the boxes. The boxes point at it with `aria-describedby`. */
  error?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  id?: string;
};

const onlyDigits = (text: string) => text.replace(/\D/g, "");

/**
 * Phone code entry: one box per digit in a row that fills the width. Typing moves forward, paste fills
 * the boxes, Backspace on an empty box moves back and clears the one before. The code is a string, so
 * clearing a box closes the gap.
 */
export function OtpField({
  length = 6,
  value,
  defaultValue = "",
  onChange,
  onComplete,
  status = "default",
  error,
  disabled,
  autoFocus,
  id,
}: OtpFieldProps) {
  const ids = useFieldIds(id);
  const [inner, setInner] = useState(defaultValue);
  const code = (value ?? inner).slice(0, length);
  const [focused, setFocused] = useState<number | null>(null);
  const boxes = useRef<Array<HTMLInputElement | null>>([]);
  const codeRef = useRef(code);
  codeRef.current = code;
  const focusAfter = useRef<number | null>(null);

  useLayoutEffect(() => {
    if (focusAfter.current !== null) {
      boxes.current[focusAfter.current]?.focus();
      focusAfter.current = null;
    }
  });

  useLayoutEffect(() => {
    if (autoFocus) boxes.current[Math.min(codeRef.current.length, length - 1)]?.focus();
  }, [autoFocus, length]);

  function commit(next: string, focusIndex: number) {
    const target = Math.max(0, Math.min(focusIndex, length - 1));
    if (next === codeRef.current) {
      boxes.current[target]?.focus();
      return;
    }
    focusAfter.current = target;
    if (value === undefined) setInner(next);
    onChange?.(next);
    if (next.length === length) onComplete?.(next);
  }

  function insert(index: number, digits: string) {
    if (digits === "") return;
    // A full code (paste, or the phone's one-time-code autofill) replaces everything from the first box.
    const start = digits.length >= length ? 0 : index;
    const next = (codeRef.current.slice(0, start) + digits + codeRef.current.slice(start + digits.length)).slice(
      0,
      length,
    );
    commit(next, start + digits.length);
  }

  function removeAt(index: number, focusIndex: number) {
    commit(codeRef.current.slice(0, index) + codeRef.current.slice(index + 1), focusIndex);
  }

  function onKeyDown(index: number, event: KeyboardEvent<HTMLInputElement>) {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    switch (event.key) {
      case "Backspace":
        event.preventDefault();
        if (index < codeRef.current.length) removeAt(index, index);
        else if (index > 0) removeAt(index - 1, index - 1);
        break;
      case "Delete":
        event.preventDefault();
        if (index < codeRef.current.length) removeAt(index, index);
        break;
      case "ArrowLeft":
        event.preventDefault();
        boxes.current[Math.max(0, index - 1)]?.focus();
        break;
      case "ArrowRight":
        event.preventDefault();
        boxes.current[Math.min(index + 1, length - 1)]?.focus();
        break;
      default:
    }
  }

  function onPaste(index: number, event: ClipboardEvent<HTMLInputElement>) {
    event.preventDefault();
    insert(index, onlyDigits(event.clipboardData.getData("text")));
  }

  function onFocus(index: number, event: FocusEvent<HTMLInputElement>) {
    // The next digit always goes in the first empty box: a click further along lands there instead.
    const first = Math.min(codeRef.current.length, length - 1);
    if (index > first) {
      boxes.current[first]?.focus();
      return;
    }
    setFocused(index);
    event.currentTarget.select();
  }

  const current = focused ?? Math.min(code.length, length - 1);
  const invalid = status === "error";

  return (
    <div className="ss-otp-field">
      <div className="ss-otp" role="group" aria-label={t("fields.otp.group")} data-status={status}>
        {Array.from({ length }, (_, index) => (
          <CodeDigit
            // biome-ignore lint/suspicious/noArrayIndexKey: the boxes are fixed positions, never reordered
            key={index}
            value={code[index] ?? ""}
            ariaLabel={t("fields.otp.digit", { n: index + 1 })}
            status={status}
            current={status === "default" && !disabled && index === current}
            disabled={disabled}
            describedBy={invalid && error ? ids.messageId : undefined}
            autoComplete={index === 0 ? "one-time-code" : "off"}
            inputRef={(el) => {
              boxes.current[index] = el;
            }}
            onChange={(raw) => {
              const digits = onlyDigits(raw);
              if (digits === "") removeAt(index, index);
              else insert(index, digits);
            }}
            onKeyDown={(event) => onKeyDown(index, event)}
            onPaste={(event) => onPaste(index, event)}
            onFocus={(event) => onFocus(index, event)}
            onBlur={() => setFocused((f) => (f === index ? null : f))}
          />
        ))}
      </div>
      {error && invalid ? <FieldMessage id={ids.messageId}>{error}</FieldMessage> : null}
    </div>
  );
}
