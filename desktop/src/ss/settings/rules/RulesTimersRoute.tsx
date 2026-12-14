import { t } from "@signal-story/i18n";
import { Button, Notice } from "@signal-story/ui";
import { RulesTimersScreen } from "./RulesTimersScreen.tsx";
import { type RulesApi, useRulesSettings } from "./useRulesSettings.ts";

// Settings, Rules and timers on a real relay (P6-T58): the screen, fed by `useRulesSettings`. The route file
// (app/routes/settings.rules.tsx) passes the app's one API client.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export function RulesTimersRoute({
  api,
  unsaved,
  needsCount,
}: {
  api: RulesApi;
  /** The board's first-paint unsaved bar. The app route leaves it off; the harness passes the fixture's. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav, when the caller has it. */
  needsCount?: number;
}) {
  const state = useRulesSettings(api, { unsaved, needsCount });
  if (state.status === "loading")
    return <p role="status">{t("p6.rules.loading")}</p>;
  if (state.status === "failed")
    return (
      <Notice surface="admin" tone="danger" layout="row">
        <span>{t("p6.rules.loadError")}</span>
        <Button size="admin-34" variant="secondary" onClick={state.retry}>
          {t("signIn.unreachable.tryAgain")}
        </Button>
      </Notice>
    );
  return (
    <RulesTimersScreen
      vm={state.vm}
      sectionHooks={state.sectionHooks}
      onSave={state.onSave}
    />
  );
}
