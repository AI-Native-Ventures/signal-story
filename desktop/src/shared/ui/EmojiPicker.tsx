import Picker from "@emoji-mart/react";
import * as React from "react";

import { emojiMartData } from "@/shared/ui/emojiMartPrewarm";

/**
 * Reach into the `em-emoji-picker` shadow root and disable spellcheck,
 * autocorrect, and autocapitalize on its search input. When `autoFocus` is
 * true, also focus the input so the cursor lands there immediately — this
 * makes focus deterministic and owned by us, preventing Radix's focus-scope
 * from racing emoji-mart's own async focus call and winning.
 *
 * emoji-mart mounts the custom element and its shadow content asynchronously,
 * so the input is not present on first render. A MutationObserver on the
 * shadow root watches for the input to appear, applies the attributes once,
 * then disconnects. Returns a cleanup function for `useEffect`.
 */
function disableSearchInputCorrections(
  host: HTMLElement,
  autoFocus: boolean,
): () => void {
  const picker = host.querySelector("em-emoji-picker");
  const shadowRoot = picker?.shadowRoot ?? null;
  if (!shadowRoot) {
    return () => undefined;
  }
  // shadowRoot is ShadowRoot here; capture as a typed const so the nested
  // closure doesn't re-widen to ShadowRoot | null.
  const root: ShadowRoot = shadowRoot;

  function applyAttributes() {
    const input = root.querySelector<HTMLInputElement>('input[type="search"]');
    if (!input) return false;
    input.spellcheck = false;
    input.setAttribute("autocorrect", "off");
    input.setAttribute("autocapitalize", "off");
    if (autoFocus) {
      input.focus();
    }
    return true;
  }

  // Fast path: input already present (e.g. picker re-mount from hot cache).
  if (applyAttributes()) {
    return () => undefined;
  }

  // Slow path: wait for the shadow subtree to include the input.
  const observer = new MutationObserver(() => {
    if (applyAttributes()) {
      observer.disconnect();
    }
  });
  observer.observe(root, { childList: true, subtree: true });
  return () => observer.disconnect();
}

/**
 * The one emoji picker for the whole app. Every place that lets a user choose
 * an emoji, whether composing a message or reacting to one, renders this, so
 * the config can't drift across call sites. Selection is normalized to a single
 * string: the emoji's `native` glyph.
 *
 * Only the raw picker lives here, not the Popover/trigger. Those differ per
 * site (ghost button vs dialog content).
 */
type EmojiPickerProps = {
  /** Autofocus the search field when the picker mounts (e.g. reaction popovers). */
  autoFocus?: boolean;
  /** Called with the chosen emoji's `native` glyph. */
  onSelect: (emoji: string) => void;
  /** Number of emoji columns. Defaults to the compact picker used elsewhere. */
  perLine?: number;
};

export const EmojiPicker = React.memo(function EmojiPicker({
  autoFocus = false,
  onSelect,
  perLine = 8,
}: EmojiPickerProps) {
  const hostRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    if (!hostRef.current) return;
    return disableSearchInputCorrections(hostRef.current, autoFocus);
  }, [autoFocus]);

  return (
    <div ref={hostRef}>
      <Picker
        autoFocus={autoFocus}
        data={emojiMartData}
        maxFrequentRows={2}
        onEmojiSelect={(emoji: { native?: string }) => {
          // Ignore a malformed selection without a native glyph.
          if (emoji.native) {
            onSelect(emoji.native);
          }
        }}
        perLine={perLine}
        previewPosition="bottom"
        set="native"
        skinTonePosition="search"
        theme="auto"
      />
    </div>
  );
});
