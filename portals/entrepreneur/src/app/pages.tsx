// The two pages the app itself draws, so nobody lands on a dead end: the load error (with a retry) and the page nobody drew.
// Library components only. The copy is entrepreneur.common.* (packages/i18n/locales/ss-entrepreneur/common.en.json): no board
// draws these two states, so the words are invented and listed in the task report for approval.
import { t } from "@signal-story/i18n";
import { Button, EmptyState } from "@signal-story/ui";
import { useRouter } from "@tanstack/react-router";
import type { ErrorComponentProps } from "@tanstack/react-router";

/** The guard could not ask who is signed in (a network failure, a server error). Retry asks again. */
export function LoadError({ reset }: ErrorComponentProps) {
  const router = useRouter();
  return (
    <EmptyState
      icon="alert-triangle"
      title={t("entrepreneur.common.error.title")}
      description={t("entrepreneur.common.error.description")}
      action={
        <Button
          size="phone-56"
          fullWidth
          onClick={() => {
            // reset() clears the error boundary, invalidate() runs the guard (and so GET /me) again.
            reset();
            void router.invalidate();
          }}
        >
          {t("entrepreneur.common.error.retry")}
        </Button>
      }
    />
  );
}

/** A path nobody drew. "/" has no page of its own: the guard sends the person to the page of their step. */
export function NotFound() {
  const router = useRouter();
  return (
    <EmptyState
      icon="alert-triangle"
      title={t("entrepreneur.common.notFound.title")}
      description={t("entrepreneur.common.notFound.description")}
      action={
        <Button size="phone-56" fullWidth onClick={() => void router.navigate({ to: "/" })}>
          {t("entrepreneur.common.notFound.home")}
        </Button>
      }
    />
  );
}
