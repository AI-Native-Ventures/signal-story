import { cn } from "@/shared/lib/cn";

/** Renders a native emoji glyph as text, sized to the surrounding row. */
export function EmojiGlyph({
  value,
  className,
}: {
  value: string | undefined;
  className?: string;
}) {
  if (!value) return null;
  return (
    <span
      className={cn(
        "inline-flex items-center justify-center leading-normal align-middle",
        className,
      )}
    >
      {value}
    </span>
  );
}
