import { useSyncedState } from "../screens/useSyncedState.ts";

/**
 * A text field whose value is saved when the person is done with it (blur or Enter), not on every key. `value` is what the
 * parent holds now; `toText` is how it reads in the field; `parse` turns the text into a value, or undefined when the text
 * is not one. `onSend` gets a parsed value only on `commit`, and only when it differs from the last value sent: the last
 * value sent, not the parent's, because the parent's can lag behind a round trip (typing "9" then back to "90" must send
 * both). When the parent's value changes, that value becomes the last one sent and replaces the text.
 */
export function useCommittedValue<T>(options: {
  value: T;
  toText: (value: T) => string;
  parse: (text: string) => T | undefined;
  same?: (a: T, b: T) => boolean;
  onSend?: (value: T) => void;
}) {
  const { value, toText, parse, same = Object.is, onSend } = options;
  const [text, setText] = useSyncedState(toText(value));
  const [lastSent, setLastSent] = useSyncedState(value, same);
  const commit = (typed: string) => {
    const parsed = parse(typed);
    if (parsed === undefined || same(parsed, lastSent)) return;
    setLastSent(parsed);
    onSend?.(parsed);
  };
  return { text, setText, commit };
}
