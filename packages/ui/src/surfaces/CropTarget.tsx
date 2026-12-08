import type { ReactNode } from "react";

export type CropTargetProps = {
  /** The hint inside the circle ("Drag to fit inside the circle"). Its only text. */
  children: ReactNode;
};

/**
 * Where a profile photo is fitted: a 200 square grey tile with a 160 dashed circle and a hint. It is drawing only
 * (the dashed circle shows the part of the picture that will be kept). It takes no drop or click; choosing the
 * picture is a button next to it, and the person drags the picture itself.
 */
export function CropTarget({ children }: CropTargetProps) {
  return (
    <div className="ss-crop-target">
      <div className="ss-crop-target__circle">{children}</div>
    </div>
  );
}
