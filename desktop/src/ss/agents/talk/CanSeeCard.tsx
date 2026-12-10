import { t } from "@signal-story/i18n";
import { Card, FactRows, HairlineRow } from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { TalkVm } from "./TalkScreen.vm.ts";

// The two cards beside the thread: what the agent can see (a name and its value per row) and what it cannot do (the words alone,
// a plain list: it has no values to pair them with).

const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const NAME: CSSProperties = { color: "var(--ss-color-muted)" };

export function CanSeeCard({
  canSee,
  cannot,
}: Pick<TalkVm, "canSee" | "cannot">) {
  return (
    <>
      <Card title={t("p6.agentTalk.canSee.title")}>
        <FactRows
          rows={canSee.map((row, index) => ({
            // Two rows can share a label, so the position is part of the identity.
            id: `${index}:${row.label}`,
            label: row.label,
            value: row.value,
          }))}
        />
      </Card>
      <Card title={t("p6.agentTalk.cannot.title")}>
        <ul style={LIST}>
          {cannot.map((label, index) => (
            <HairlineRow
              // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
              key={`${index}:${label}`}
              as="li"
              surface="admin"
              ruled={index < cannot.length - 1}
            >
              <span style={NAME}>{label}</span>
            </HairlineRow>
          ))}
        </ul>
      </Card>
    </>
  );
}
