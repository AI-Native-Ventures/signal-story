import type { ReactNode } from "react";

export type ThumbSize = "small" | "large" | "fluid";

export type ThumbProps = {
  src: string;
  /**
   * What the picture shows, for a screen reader. Pass `""` when the picture is decoration and the text beside it
   * says the same (a week's row that already says "3 posts"). There is no default: a post picture usually needs words.
   */
  alt: string;
  /**
   * small: 40 x 50, radius 6 (the weeks list). large: 104 x 130, radius 10 (the approval list).
   * fluid: as wide as its column, 4 by 5, radius 10 (the post grid).
   */
  size: ThumbSize;
};

/** A post picture, cropped to fill its box (`object-fit: cover`). */
export function Thumb({ src, alt, size }: ThumbProps) {
  return <img className="ss-thumb" data-size={size} src={src} alt={alt} draggable={false} />;
}

export type ThumbPlaceholderProps = {
  /** The tile's height in px. It is a context size, set by the page: 64, 70, 84 or 110 on the boards. */
  height: number;
  /** The caption in the middle: a day ("Mon") or a number. It is the tile's only text; some tiles have none. */
  children?: ReactNode;
};

const ROOT_PX = 16;

/** The empty look of a `Thumb`: a grey tile with a caption. As wide as its column, the page sets the height. */
export function ThumbPlaceholder({ height, children }: ThumbPlaceholderProps) {
  return (
    <div className="ss-thumb-placeholder" style={{ height: `${height / ROOT_PX}rem` }}>
      {children}
    </div>
  );
}
