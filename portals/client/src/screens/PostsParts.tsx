import {
  HairlineRow,
  Icon,
  IconButton,
  TextLink,
  Thumb,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";

// Parts the posts screens share (WeekPosts, Approve, AllWeeks). They hold no words: every label comes in as a prop, so
// each screen reads only its own locale file.

const STEPPER: CSSProperties = {
  flex: "none",
  display: "flex",
  alignItems: "center",
  borderRadius: "var(--ss-radius-14)",
  background: "var(--ss-color-fill)",
};
const STEP_OFF: CSSProperties = {
  flex: "none",
  width: 48,
  height: 48,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  color: "var(--ss-color-faint)",
};
const STEP_TITLE_LINK: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  height: 44,
  textDecoration: "none",
  color: "var(--ss-color-ink)",
};
const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-media-title-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-media-title-weight)",
};
const STEP_HINT: CSSProperties = {
  fontSize: "var(--ss-type-eyebrow-size)",
  color: "var(--ss-color-muted)",
  textDecoration: "underline",
};

export type StepLink = {
  /** Where the arrow goes. */
  href: string;
  /** What a screen reader says for the arrow (the arrow has no text), for example "Older week". */
  label: string;
};

export type PostsStepperProps = {
  /** The period in the middle, for example "December, week 2". */
  title: string;
  /** The small underlined line under it, for example "All months". The whole middle is one link to `hintHref`. */
  hint: string;
  hintHref: string;
  /** The arrow on the left (older). Null when there is nothing older: a dim, inert arrow is drawn. */
  older: StepLink | null;
  /** The arrow on the right (newer). Null when there is nothing newer. */
  newer: StepLink | null;
};

/** The grey bar under the page title that steps between periods: older arrow, the period (a link), newer arrow. */
export function PostsStepper({
  title,
  hint,
  hintHref,
  older,
  newer,
}: PostsStepperProps) {
  return (
    <div style={STEPPER}>
      {older !== null ? (
        <IconButton
          icon="chevron-left"
          label={older.label}
          size="plain"
          href={older.href}
        />
      ) : (
        <span style={STEP_OFF}>
          <Icon name="chevron-left" size={22} />
        </span>
      )}
      <a href={hintHref} style={STEP_TITLE_LINK}>
        <span style={STEP_TITLE}>{title}</span>
        <span style={STEP_HINT}>{hint}</span>
      </a>
      {newer !== null ? (
        <IconButton
          icon="chevron-right"
          label={newer.label}
          size="plain"
          href={newer.href}
        />
      ) : (
        <span style={STEP_OFF}>
          <Icon name="chevron-right" size={22} />
        </span>
      )}
    </div>
  );
}

const POST_TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: 6,
};
const POST_WHEN: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-accent-ink)",
};
const POST_BODY: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-ink)",
  height: 40,
  overflow: "hidden",
};

export type PostRowProps = {
  imageUrl: string;
  imageAlt: string;
  /** The small accent line: "Post on Monday", "Goes out Monday, 10:00". */
  when: string;
  /** The post's text, cut to two lines. */
  text: string;
  /** The buttons or the answer under the text. */
  children: ReactNode;
};

/** One post in a list: its picture (104 x 130), when it is posted, its text, then what the owner can do. */
export function PostRow({
  imageUrl,
  imageAlt,
  when,
  text,
  children,
}: PostRowProps) {
  return (
    <HairlineRow
      surface="phone"
      as="li"
      gap={14}
      align="stretch"
      justify="start"
    >
      <Thumb src={imageUrl} alt={imageAlt} size="large" />
      <div style={POST_TEXT}>
        <span style={POST_WHEN}>{when}</span>
        <span style={POST_BODY}>{text}</span>
        {children}
      </div>
    </HairlineRow>
  );
}

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};

/** The list the post rows sit in. */
export function PostList({ children }: { children: ReactNode }) {
  return <ul style={LIST}>{children}</ul>;
}

const TEASER: CSSProperties = {
  flex: "none",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  height: 44,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};

/** A line of underlined text, 44 high, centred above the tab bar (the "Too busy?" and "Want to OK every post first?" links). */
export function FootLink({
  href,
  children,
}: {
  href: string;
  children: ReactNode;
}) {
  return (
    <div style={TEASER}>
      <TextLink href={href} inheritText>
        {children}
      </TextLink>
    </div>
  );
}
