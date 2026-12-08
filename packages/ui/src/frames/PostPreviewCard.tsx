import type { ReactNode } from "react";

export type PostPreviewCardProps = {
  /** When the post goes out ("Mon, 15:00"). */
  when: string;
  /** The post's picture: a photo, or the grey tile that stands in for it. */
  picture: ReactNode;
  /** The post's words. */
  children: ReactNode;
};

/** One post the agent is about to schedule, as the agent's page shows it: orange outline, time, picture, words. */
export function PostPreviewCard({ when, picture, children }: PostPreviewCardProps) {
  return (
    <div className="ss-post-preview">
      <span className="ss-post-preview__when">{when}</span>
      <div className="ss-post-preview__picture">{picture}</div>
      <span className="ss-post-preview__text">{children}</span>
    </div>
  );
}
