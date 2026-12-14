import { t } from "@signal-story/i18n";
import { Avatar, Button } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { ChatFrame } from "./CallBack.tsx";
import type { ChatPersonVm } from "./ChatPerson.vm.ts";

const REPLIES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const PERSON_ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
const NAME_STACK: CSSProperties = { display: "flex", flexDirection: "column" };
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-media-title-size)",
  fontWeight: "var(--ss-type-media-title-weight)",
  lineHeight: "normal",
};
const CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-bar-subtitle-size)",
  fontWeight: "var(--ss-type-phone-bar-subtitle-weight)",
  lineHeight: "normal",
  color: "var(--ss-color-muted)",
};

export type ChatPersonScreenProps = {
  vm: ChatPersonVm;
  /** "Call me instead": the owner wants a phone call. */
  onCallMe?: () => void;
  onSend?: (text: string) => void;
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** client/ChatPerson (board "Talk to us", a person answers): her name and picture head the same chat. */
export function ChatPersonScreen({
  vm,
  onCallMe,
  onSend,
  onBack,
}: ChatPersonScreenProps) {
  return (
    <ChatFrame
      vm={vm}
      onSend={onSend}
      onBack={onBack}
      header={
        <div style={PERSON_ROW}>
          <Avatar initials={vm.person.initials} size={32} tone="person" />
          <span style={NAME_STACK}>
            <span style={NAME}>
              {t("client.chat-person.name", { name: vm.person.firstName })}
            </span>
            <span style={CAPTION}>{t("client.chat-person.caption")}</span>
          </span>
        </div>
      }
      replies={
        <div style={REPLIES}>
          {vm.startHref === undefined ? null : (
            <Button size="phone-44" variant="secondary" href={vm.startHref}>
              {t("client.chat-person.start")}
            </Button>
          )}
          <Button
            size="phone-44"
            variant="secondary"
            onClick={() => onCallMe?.()}
          >
            {t("client.chat-person.callMe")}
          </Button>
        </div>
      }
    />
  );
}
