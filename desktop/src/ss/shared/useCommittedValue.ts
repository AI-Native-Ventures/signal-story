import { useState } from "react";

/**
 * A text field whose value is saved when the person is done with it (blur or Enter), not on every key. `value` is what the
 * parent holds now; `toText` is how a value reads in the field; `parse` turns the text into a value, or undefined when the
 * text is not one. `onSend` gets a parsed value only on `commit`, and only when it differs from the last value sent: the last
 * value sent, not the parent's, because the parent's can lag behind a round trip (typing "9" then back to "90" must send both).
 *
 * When the parent's value changes, that value becomes the comparison base and, when the person has nothing uncommitted in the
 * field, it replaces the text. An edit in progress is never overwritten: what the person typed stays, and committing it sends
 * it against the newest value. `cancel` (Escape) puts the last value sent back in the field and sends nothing.
 */
export function useCommittedValue<T>(options: {
  value: T;
  toText: (value: T) => string;
  parse: (text: string) => T | undefined;
  same?: (a: T, b: T) => boolean;
  onSend?: (value: T) => void;
}) {
  const { value, toText, parse, same = Object.is, onSend } = options;
  const [text, setText] = useState(toText(value));
  // `seen`: the parent's value last looked at. `lastSent`: the base a commit compares with. `clean`: the text that holds no
  // uncommitted edit (what the field showed when it last matched the base).
  const [base, setBase] = useState({
    seen: value,
    lastSent: value,
    clean: toText(value),
  });
  let current = base;
  if (!same(base.seen, value)) {
    current = { seen: value, lastSent: value, clean: toText(value) };
    setBase(current);
    // No edit in progress (the text is what the field last showed clean): follow the parent. Otherwise leave the typing.
    if (text === base.clean) setText(current.clean);
  }
  const commit = (typed: string) => {
    const parsed = parse(typed);
    // Not a value: the field keeps the text and its error, and nothing is sent.
    if (parsed === undefined) return;
    const changed = !same(parsed, current.lastSent);
    setBase({ ...current, lastSent: parsed, clean: typed });
    if (changed) onSend?.(parsed);
  };
  const cancel = () => {
    const restored = toText(current.lastSent);
    setText(restored);
    setBase({ ...current, clean: restored });
  };
  return { text, setText, commit, cancel };
}
