/** The sizes the boards draw. The initials' font size is tied to the size by the `avatar` ladder in tokens.json. */
export type AvatarSize = 28 | 32 | 36 | 40 | 44 | 52 | 56 | 72 | 88 | 200;

/** Colour pair by who the person is: staff neutral, entrepreneurs person (purple), the owner peach. */
export type AvatarTone = "neutral" | "person" | "peach" | "info" | "pink" | "accent";

export type AvatarProps = {
  initials: string;
  size: AvatarSize;
  tone?: AvatarTone;
  /** Admin lists draw a rounded square (radius 12) at 36 and 52. Everything else is a circle. */
  shape?: "circle" | "square";
  /** The person's name. Set it where the initials stand alone; leave it out where the name is written beside them. */
  label?: string;
};

export function Avatar({ initials, size, tone = "neutral", shape = "circle", label }: AvatarProps) {
  return (
    <span
      className="ss-avatar"
      data-size={size}
      data-tone={tone}
      data-shape={shape}
      {...(label ? { role: "img", "aria-label": label } : {})}
    >
      {initials}
    </span>
  );
}
