import { t } from "@signal-story/i18n";
import { AgentPortrait, Badge, Card, HairlineRow } from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { ProfileVm } from "./ProfileScreen.vm.ts";

// The right column: About (a paragraph and three facts), Works with, and Can use.

const STACK: CSSProperties = { display: "flex", flexDirection: "column" };
// The board sets the paragraph at 15 on a 23 line. The 23 is the one line-height token of that value (the phone bubble's).
const PARAGRAPH: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-admin-body-size)",
  lineHeight: "var(--ss-type-phone-bubble-line-height)",
};
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const STRONG: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const PARTNER_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const PARTNER_NAME: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const PARTNER_WHY: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const TAGS: CSSProperties = {
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-6)",
};

export function AboutCard({ about }: { about: ProfileVm["about"] }) {
  const facts = [
    {
      id: "started",
      label: t("p6.agentProfile.about.started"),
      value: about.started,
    },
    {
      id: "instructions",
      label: t("p6.agentProfile.about.instructions"),
      value: t("p6.agentProfile.about.version", {
        version: about.instructionsVersion,
        date: about.instructionsDate,
      }),
    },
    {
      id: "answersTo",
      label: t("p6.agentProfile.about.answersTo"),
      value: about.answersTo,
    },
  ];
  return (
    <>
      <Card title={t("p6.agentProfile.about.title")}>
        <p style={PARAGRAPH}>{about.description}</p>
        <div style={STACK}>
          {facts.map((fact, index) => (
            <HairlineRow
              key={fact.id}
              surface="admin"
              ruled={index < facts.length - 1}
            >
              <span style={MUTED}>{fact.label}</span>
              <span style={STRONG}>{fact.value}</span>
            </HairlineRow>
          ))}
        </div>
      </Card>
      <Card title={t("p6.agentProfile.worksWith.title")}>
        <div style={STACK}>
          {about.worksWith.map((partner) => (
            <HairlineRow
              key={`${partner.agent}:${partner.why}`}
              surface="admin"
              gap={12}
            >
              <AgentPortrait agent={partner.agent} size={36} decorative />
              <span style={PARTNER_TEXT}>
                <span style={PARTNER_NAME}>
                  {t(`status.agents.${partner.agent}`)}
                </span>
                <span style={PARTNER_WHY}>{partner.why}</span>
              </span>
            </HairlineRow>
          ))}
        </div>
      </Card>
      <Card title={t("p6.agentProfile.canUse.title")}>
        <ul style={TAGS}>
          {about.canUse.map((item) => (
            <li key={item}>
              <Badge tone="neutral">{item}</Badge>
            </li>
          ))}
        </ul>
      </Card>
    </>
  );
}
