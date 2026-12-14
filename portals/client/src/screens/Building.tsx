import { t } from "@signal-story/i18n";
import {
  Button,
  CheckBadge,
  Modal,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StepMarker,
  StickyFooter,
  WhatsAppBubble,
  WhatsAppMock,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type { BuildingVm } from "./Building.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-12)",
};
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  fontWeight: "var(--ss-type-phone-lede-weight)",
  color: "var(--ss-color-muted)",
};
const STEPS: CSSProperties = {
  listStyle: "none",
  margin: 0,
  padding: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-20)",
};
const STEP: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-14)",
  alignItems: "flex-start",
};
// The tick is 28 and the numbers are 32, so the tick takes 2 either side to keep the text in one column.
const DONE_MARK: CSSProperties = {
  flex: "none",
  display: "flex",
  margin: "0 2px",
};
const STEP_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const STEP_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-item-title-size)",
  lineHeight: "var(--ss-type-phone-item-title-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const STEP_NOTE: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-caption-weight)",
  color: "var(--ss-color-muted)",
};
const FREE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-body-sm-weight)",
  color: "var(--ss-color-ink)",
};
const MOCK_BOX: CSSProperties = { height: 320 };

export type BuildingScreenProps = {
  vm: BuildingVm;
  /** "Wrong number? Change it" was clicked: the link goes to `vm.changeHref`. */
  onChange?: (event: MouseEvent<HTMLElement>) => void;
};

/**
 * client/Building (board "We're building your preview."): the owner can close the page. Three steps say where things
 * stand, a note says nothing is owed yet, and "See the message you will get" opens the WhatsApp message as a picture.
 */
export function BuildingScreen({ vm, onChange }: BuildingScreenProps) {
  const [showing, setShowing] = useState(false);
  return (
    <PhoneShell
      topBar={<PhoneTopBar />}
      footer={
        <StickyFooter>
          <Button
            size="phone-text"
            variant="ghost"
            fullWidth
            onClick={() => setShowing(true)}
          >
            {t("client.building.seeMessage")}
          </Button>
          <Button
            size="phone-text"
            variant="ghost"
            fullWidth
            href={vm.changeHref}
            onClick={onChange}
          >
            {t("client.building.change")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <CheckBadge size={64} decorative />
        <PageTitle surface="phone">{t("client.building.title")}</PageTitle>
        <p style={LEDE}>{t("client.building.intro")}</p>
      </div>
      <ol style={STEPS} aria-label={t("client.building.steps.label")}>
        <li style={STEP}>
          <span style={DONE_MARK}>
            <StepMarker state="done" surface="phone" />
          </span>
          <span style={STEP_TEXT}>
            <span style={STEP_TITLE}>
              {t("client.building.steps.confirmed.title")}
            </span>
            <span style={STEP_NOTE}>
              {t("client.building.steps.confirmed.text", {
                name: vm.businessName,
                area: vm.area,
              })}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="current" n={2} surface="phone" />
          <span style={STEP_TEXT}>
            <span style={STEP_TITLE}>
              {vm.posts === 1
                ? t("client.building.steps.designing.titleOne")
                : t("client.building.steps.designing.title", {
                    posts: vm.posts,
                  })}
            </span>
            <span style={STEP_NOTE}>
              {t("client.building.steps.designing.text")}
            </span>
          </span>
        </li>
        <li style={STEP}>
          <StepMarker state="todo" n={3} surface="phone" />
          <span style={STEP_TEXT}>
            <span style={STEP_TITLE}>
              {t("client.building.steps.arrives.title")}
            </span>
            <span style={STEP_NOTE}>
              {t("client.building.steps.arrives.text", { phone: vm.phone })}
            </span>
          </span>
        </li>
      </ol>
      <Panel surface="phone">
        <p style={FREE}>{t("client.building.free")}</p>
      </Panel>
      <Modal
        surface="phone"
        open={showing}
        onClose={() => setShowing(false)}
        title={t("client.building.mock.sheetTitle")}
      >
        <div style={MOCK_BOX}>
          <WhatsAppMock
            name={t("client.building.mock.name")}
            status={t("client.building.mock.status")}
            alternative={t("client.building.mock.alternative")}
          >
            <WhatsAppBubble action={t("client.building.mock.action")}>
              {t("client.building.mock.text")}
            </WhatsAppBubble>
          </WhatsAppMock>
        </div>
      </Modal>
    </PhoneShell>
  );
}
