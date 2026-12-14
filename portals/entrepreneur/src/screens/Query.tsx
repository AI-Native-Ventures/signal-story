import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  PhoneField,
  PhoneShell,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import type { StepKey } from "./ClientView.vm.ts";
import { type QuerySend, type QueryVm, canSendQuery } from "./Query.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const STEPS: StepKey[] = ["brought_in", "got_yes", "got_payment"];

const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const GROUP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};

export type QueryScreenProps = {
  vm: QueryVm;
  /** Send was tapped with a step picked and enough words. */
  onSend?: (body: QuerySend) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Query: which step is missing, what happened, send to Signal Story. */
export function QueryScreen({ vm, onSend, onNavigate }: QueryScreenProps) {
  const labelId = useId();
  // What she has changed. Until she changes something the view model's own value shows, so a new view model is never ignored.
  const [edits, setEdits] = useState<{ step?: StepKey | null; text?: string }>(
    {},
  );
  const step = edits.step !== undefined ? edits.step : vm.step;
  const text = edits.text !== undefined ? edits.text : vm.text;
  const ready = canSendQuery(step, text);
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={`${TEAM_PATHS.clients}/${vm.businessId}`}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            disabled={!ready}
            onClick={() => {
              if (step !== null && ready) onSend?.({ step, text: text.trim() });
            }}
          >
            {t("entrepreneur.query.send")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.query.title")}
        lede={t("entrepreneur.query.lede", {
          name: vm.businessName,
          percent: vm.percent,
        })}
      />
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings borders and a legend the board does not draw */}
      <div style={GROUP} role="group" aria-labelledby={labelId}>
        <span id={labelId} style={GROUP_LABEL}>
          {t("entrepreneur.query.which")}
        </span>
        {STEPS.map((key) => (
          <ChoiceCard
            key={key}
            selected={step === key}
            onChange={() => setEdits((e) => ({ ...e, step: key }))}
          >
            <ChoiceCardText title={t(`entrepreneur.query.step.${key}`)} />
          </ChoiceCard>
        ))}
      </div>
      <PhoneField
        label={t("entrepreneur.query.what")}
        value={text}
        onChange={(value) => setEdits((e) => ({ ...e, text: value }))}
      />
    </PhoneShell>
  );
}
