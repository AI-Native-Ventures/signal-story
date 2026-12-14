import {
  AdminNav,
  AdminShell,
  Button,
  EmptyState,
  PageTitle,
  Spinner,
  VisuallyHidden,
} from "@signal-story/ui";
import type { ComponentProps, CSSProperties } from "react";

// What a wired page shows while its data loads, when it could not be loaded, when the role may not see it and when the
// record is not there. Like HomeState: the admin frame stays so the nav is always there to leave by. Library parts and
// tokens only; the words come from the page that uses it.

export type WireStateWords = {
  title: string;
  loading: string;
  failed: string;
  forbidden: string;
  notFound: string;
  retry: string;
};

export type WireStateProps = {
  state: "loading" | "failed" | "forbidden" | "notFound";
  active: ComponentProps<typeof AdminNav>["active"];
  words: WireStateWords;
  /** "Try again" (failed only). */
  onRetry?: () => void;
};

const BODY: CSSProperties = {
  flex: 1,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  minHeight: 320,
};

export function WireState({ state, active, words, onRetry }: WireStateProps) {
  return (
    <AdminShell nav={<AdminNav active={active} />}>
      <PageTitle surface="admin">{words.title}</PageTitle>
      <div style={BODY} role="status" aria-live="polite">
        {state === "loading" ? (
          <>
            <Spinner />
            <VisuallyHidden>{words.loading}</VisuallyHidden>
          </>
        ) : state === "forbidden" ? (
          <EmptyState icon="lock" title={words.forbidden} />
        ) : state === "notFound" ? (
          <EmptyState icon="alert-triangle" title={words.notFound} />
        ) : (
          <EmptyState
            icon="alert-triangle"
            title={words.failed}
            action={
              <Button variant="secondary" size="admin-36" onClick={onRetry}>
                {words.retry}
              </Button>
            }
          />
        )}
      </div>
    </AdminShell>
  );
}
