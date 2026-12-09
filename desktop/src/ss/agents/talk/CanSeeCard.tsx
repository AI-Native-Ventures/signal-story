import { t } from "@signal-story/i18n";
import { Card } from "@signal-story/ui";
import { FactRows } from "../FactRows.tsx";
import type { TalkVm } from "./TalkScreen.vm.ts";

// The two cards beside the thread: what the agent can see (a name and its value per row) and what it cannot do (the words alone).

export function CanSeeCard({
  canSee,
  cannot,
}: Pick<TalkVm, "canSee" | "cannot">) {
  return (
    <>
      <Card title={t("p6.agentTalk.canSee.title")}>
        <FactRows rows={canSee} />
      </Card>
      <Card title={t("p6.agentTalk.cannot.title")}>
        <FactRows rows={cannot.map((label) => ({ label }))} />
      </Card>
    </>
  );
}
