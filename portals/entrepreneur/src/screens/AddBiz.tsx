import { t } from "@signal-story/i18n";
import {
  Button,
  Notice,
  PageTitle,
  PhoneField,
  PhoneShell,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import {
  type AddBizSend,
  type AddBizVm,
  canAddBusiness,
  lookupAppliesTo,
} from "./AddBiz.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";

const EXISTS_NOTE: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-2)",
  padding: "var(--ss-space-16)",
  borderRadius: "var(--ss-radius-16)",
  border: "var(--ss-border-attention-tint)",
  background: "var(--ss-color-accent-tint)",
};
const EXISTS_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const EXISTS_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

export type AddBizScreenProps = {
  vm: AddBizVm;
  /** The number field lost focus with a number in it: the wiring asks the server and hands back a new `lookup`. */
  onCheckNumber?: (number: string) => void;
  /** Add to my calls was tapped with all three fields filled. */
  onAdd?: (body: AddBizSend) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/AddBiz: name, the owner's number and area; "We already have this business" when the server says so. */
export function AddBizScreen({
  vm,
  onCheckNumber,
  onAdd,
  onNavigate,
}: AddBizScreenProps) {
  // What she has changed; until she changes a field the view model's own value shows.
  const [edits, setEdits] = useState<Partial<AddBizSend>>({});
  const fields: AddBizSend = {
    name: edits.name ?? vm.name,
    number: edits.number ?? vm.number,
    area: edits.area ?? vm.area,
  };
  // The lookup answer counts only for the number it checked. Editing the number clears it (no note, no Add)
  // until she leaves the field and the wiring hands back the new number's answer.
  const lookup = lookupAppliesTo(vm.lookup, fields.number) ? vm.lookup : null;
  const ready = lookup !== null && canAddBusiness(fields, lookup);
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.link}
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
              if (ready)
                onAdd?.({
                  name: fields.name.trim(),
                  number: fields.number.trim(),
                  area: fields.area.trim(),
                });
            }}
          >
            {t("entrepreneur.add-biz.add")}
          </Button>
        </StickyFooter>
      }
    >
      <PageTitle surface="phone">{t("entrepreneur.add-biz.title")}</PageTitle>
      <PhoneField
        label={t("entrepreneur.add-biz.name")}
        value={fields.name}
        onChange={(name) => setEdits((e) => ({ ...e, name }))}
      />
      {/* biome-ignore lint/a11y/noStaticElementInteractions: blur bubbles from the number field, so the check runs when she leaves it */}
      <div
        onBlur={() =>
          fields.number.trim() !== "" && onCheckNumber?.(fields.number.trim())
        }
      >
        <PhoneField
          label={t("entrepreneur.add-biz.number")}
          type="tel"
          value={fields.number}
          onChange={(number) => setEdits((e) => ({ ...e, number }))}
        />
      </div>
      <PhoneField
        label={t("entrepreneur.add-biz.area")}
        value={fields.area}
        onChange={(area) => setEdits((e) => ({ ...e, area }))}
      />
      {lookup?.state === "exists" ? (
        // The library notice sets 10 between its lines and a 17 title; this board draws 2 and a 16 title.
        <div role="status" style={EXISTS_NOTE}>
          <span style={EXISTS_TITLE}>{t("entrepreneur.add-biz.exists")}</span>
          <span style={EXISTS_TEXT}>
            {t("entrepreneur.add-biz.existsNote", {
              percent: lookup.upToPercent,
            })}
          </span>
        </div>
      ) : null}
      {lookup?.state === "stopped" ? (
        <Notice
          surface="phone"
          tone="danger"
          title={t("entrepreneur.add-biz.stopped")}
        >
          {null}
        </Notice>
      ) : null}
    </PhoneShell>
  );
}
