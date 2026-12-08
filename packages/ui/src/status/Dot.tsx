export type DotTone = "ink" | "faint" | "success" | "muted" | "danger" | "info" | "person" | "accent";

export type DotProps = {
  tone: DotTone;
  /** 10 is the status dot, 9 the unread dot. */
  size?: 9 | 10;
  /** A white 2px ring around the dot, for the unread dot that sits on a button corner. */
  ring?: boolean;
  /**
   * What the dot means in words. A dot that carries status must set it, so the meaning is not colour only.
   * Without it the dot is decoration and hidden from screen readers (the text beside it says the same).
   */
  label?: string;
};

export function Dot({ tone, size = 10, ring = false, label }: DotProps) {
  return (
    <span
      className="ss-dot"
      data-tone={tone}
      data-size={size}
      data-ring={ring ? "true" : undefined}
      {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })}
    />
  );
}
