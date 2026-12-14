import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  Notice,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
  TextArea,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import {
  CHANGE_TOPICS,
  type ChangeSend,
  type ChangeTopic,
  type ChangeVm,
  canSendChange,
} from "./Change.vm.ts";

const WHAT_ID = "change-what";
const WHAT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
// A fieldset names the group; its own border, padding and margin are taken off.
const CARDS: CSSProperties = {
  border: 0,
  margin: 0,
  padding: 0,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: 10,
};

// The board puts 8 between the label and the field (the library's own labelled field puts 6), so the label is drawn here.
const FIELD_ID = "change-field";
const FIELD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const FIELD_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};

export type ChangeScreenProps = {
  vm: ChangeVm;
  /** The owner tapped Send. Only called with a topic chosen and words typed (the words are trimmed). */
  onSend?: (send: ChangeSend) => void;
};

/** The card's words for a topic. Literal keys, so the source scan can read each one. Exported for its guard test. */
export function topicText(topic: ChangeTopic): string {
  switch (topic) {
    case "wording_prices":
      return t("client.change.topics.wording_prices");
    case "photos":
      return t("client.change.topics.photos");
    case "hours_contact":
      return t("client.change.topics.hours_contact");
    case "other":
      return t("client.change.topics.other");
    default:
      throw new Error(`unknown topic: ${String(topic)}`);
  }
}

/**
 * client/Change (Ask for a change): four topic cards, the owner's words and Send. Send is blocked until a card is chosen
 * and there are words. The topic and the words follow the view model when it changes; between changes they are the
 * owner's own typing. A change about a post (Fix this) carries the post's id.
 */
export function ChangeScreen({ vm, onSend }: ChangeScreenProps) {
  const [topic, setTopic] = useState<ChangeTopic | null>(vm.topic);
  const [body, setBody] = useState(vm.body);
  const [seenTopic, setSeenTopic] = useState<ChangeTopic | null>(vm.topic);
  const [seenBody, setSeenBody] = useState(vm.body);
  if (seenTopic !== vm.topic) {
    setSeenTopic(vm.topic);
    setTopic(vm.topic);
  }
  if (seenBody !== vm.body) {
    setSeenBody(vm.body);
    setBody(vm.body);
  }

  const tabs: TabBarLink[] = [
    {
      id: "home",
      label: t("client.change.tabs.home"),
      icon: "home",
      href: "/",
    },
    {
      id: "posts",
      label: t("client.change.tabs.posts"),
      icon: "grid",
      href: "/posts",
    },
    {
      id: "photos",
      label: t("client.change.tabs.photos"),
      icon: "camera",
      href: "/photos",
    },
    {
      id: "plan",
      label: t("client.change.tabs.plan"),
      icon: "card",
      href: "/billing",
    },
  ];

  function send() {
    if (topic === null) return;
    const words = body.trim();
    onSend?.(
      vm.postId === null
        ? { topic, body: words }
        : { topic, body: words, postId: vm.postId },
    );
  }

  return (
    <PhoneShell
      topBar={<PhoneTopBar backHref={vm.backHref} meta={vm.business} />}
      tabBar={<TabBar items={tabs} active="home" />}
    >
      <PageTitle surface="phone">{t("client.change.title")}</PageTitle>
      <fieldset aria-labelledby={WHAT_ID} style={CARDS}>
        <span id={WHAT_ID} style={WHAT}>
          {t("client.change.what")}
        </span>
        {CHANGE_TOPICS.map((option) => (
          <ChoiceCard
            key={option}
            selected={topic === option}
            onChange={() => setTopic(option)}
          >
            <ChoiceCardText title={topicText(option)} />
          </ChoiceCard>
        ))}
      </fieldset>
      <div style={FIELD}>
        <label htmlFor={FIELD_ID} style={FIELD_LABEL}>
          {t("client.change.bodyLabel")}
        </label>
        <TextArea
          surface="phone"
          id={FIELD_ID}
          placeholder={t("client.change.bodyPlaceholder")}
          rows={3}
          value={body}
          onChange={setBody}
        />
      </div>
      {vm.sendFailed ? (
        <Notice surface="phone" tone="danger">
          {t("client.change.sendFailed")}
        </Notice>
      ) : null}
      <Button
        size="phone-56"
        loading={vm.sending}
        softDisabled={!canSendChange(topic, body)}
        onClick={send}
      >
        {t("client.change.send")}
      </Button>
    </PhoneShell>
  );
}
