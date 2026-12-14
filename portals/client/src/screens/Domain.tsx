import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  PageTitle,
  Panel,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type { DomainChoice, DomainRequest, DomainVm } from "./Domain.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
// The board's lede under this title is the larger 17 over 24 line (the phone lede role).
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};
// A fieldset groups the cards for assistive technology; its own border, padding and margin are taken off.
const CHOICES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
  margin: 0,
  padding: 0,
  border: 0,
  minWidth: 0,
};
const NOTE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

const CHOICE_LIST: readonly { id: DomainChoice; text: string }[] = [
  { id: "has_login", text: "hasLogin" },
  { id: "no_login", text: "noLogin" },
  { id: "need_one", text: "needOne" },
  { id: "not_sure", text: "notSure" },
];

/** The first two choices are the ones where the owner already has an address, so we ask what it is. */
function asksForAddress(choice: DomainChoice | null): boolean {
  return choice === "has_login" || choice === "no_login";
}

export type DomainScreenProps = {
  vm: DomainVm;
  /** Continue was pressed with an answer (and an address where one is needed). Not called while Continue cannot be pressed. */
  onContinue?: (request: DomainRequest) => void;
  /** The back arrow. The router calls `preventDefault()` for a plain left click; without it the arrow is a plain link. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/Domain: does the owner already have a website address? Picking "yes" asks for it, anything else does not. */
export function DomainScreen({ vm, onContinue, onBack }: DomainScreenProps) {
  // What the owner picked and typed holds only while the view model it was made against is still the one on screen: a new
  // `choice` or `address` from the host wins, so nothing stale is ever sent. `asked` is whether the address field has been
  // opened (by the host sending a string, or by the owner picking one of the first two cards).
  const [edit, setEdit] = useState<{
    base: { choice: DomainChoice | null; address: string | null };
    choice: DomainChoice | null;
    asked: boolean;
    text: string;
  } | null>(null);
  const current =
    edit !== null &&
    edit.base.choice === vm.choice &&
    edit.base.address === vm.address
      ? edit
      : {
          choice: vm.choice,
          asked: vm.address !== null,
          text: vm.address ?? "",
        };
  const choice = current.choice;
  const showField = asksForAddress(choice) && current.asked;
  const address = current.text.trim();
  const ready =
    choice !== null &&
    (!asksForAddress(choice) || (showField && address !== ""));

  const change = (patch: {
    choice?: DomainChoice | null;
    asked?: boolean;
    text?: string;
  }) =>
    setEdit({
      base: { choice: vm.choice, address: vm.address },
      choice: current.choice,
      asked: current.asked,
      text: current.text,
      ...patch,
    });

  const send = () => {
    if (choice === null || !ready || vm.continuing) return;
    onContinue?.({
      choice,
      address: asksForAddress(choice) ? address : null,
    });
  };

  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            softDisabled={!ready}
            loading={vm.continuing}
            onClick={send}
          >
            {t("client.domain.continue")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.domain.title")}</PageTitle>
        <p style={LEDE}>{t("client.domain.lede")}</p>
      </div>
      <fieldset style={CHOICES} aria-label={t("client.domain.choicesLabel")}>
        {CHOICE_LIST.map((item) => (
          <ChoiceCard
            key={item.id}
            selected={choice === item.id}
            // A choice is replaced by another, never taken off: there is always an answer once there is one.
            onChange={() =>
              change({
                choice: item.id,
                asked: current.asked || asksForAddress(item.id),
              })
            }
          >
            <ChoiceCardText
              title={t(`client.domain.choices.${item.text}.title`)}
              detail={t(`client.domain.choices.${item.text}.detail`)}
            />
          </ChoiceCard>
        ))}
      </fieldset>
      {showField ? (
        <PhoneField
          label={t("client.domain.address.label")}
          placeholder={t("client.domain.address.placeholder")}
          value={current.text}
          onChange={(text) => change({ text })}
          autoComplete="off"
        />
      ) : null}
      <Panel surface="phone">
        <p style={NOTE}>{t("client.domain.note", { price: vm.price })}</p>
      </Panel>
    </PhoneShell>
  );
}
