import { t } from "@signal-story/i18n";
import {
  Avatar,
  HairlineRow,
  ListRow,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { PeopleVm } from "./People.vm.ts";
import { PlanTabBar, type PlanTab } from "./PlanTabBar.tsx";
import { CAPTION, STEP_TITLE } from "./phoneText.ts";

/** Where the back arrow goes: the account page. */
const BACK_HREF = "/account";

const LIST: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
};
const TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const ROLE: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
};
const ACTIONS: CSSProperties = { display: "flex", flexDirection: "column" };

export type PeopleScreenProps = {
  vm: PeopleVm;
  /** Add a person was pressed. Only the owner can press it. */
  onAdd?: () => void;
  /** Change my number was pressed. Only the owner can press it. */
  onChangeNumber?: () => void;
  /** The back arrow calls this on a click. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
  /** A tab of the bar. */
  onTab?: (tab: PlanTab, event: MouseEvent<HTMLElement>) => void;
};

/** client/People: who can sign in, with the two ways to change it for the owner and nothing to press for a helper. */
export function PeopleScreen({
  vm,
  onAdd,
  onChangeNumber,
  onBack,
  onTab,
}: PeopleScreenProps) {
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={BACK_HREF}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      tabBar={<PlanTabBar active="plan" onNavigate={onTab} />}
    >
      <PageTitle surface="phone">{t("client.people.title")}</PageTitle>
      <ul style={LIST}>
        {vm.people.map((person) => (
          <HairlineRow as="li" surface="phone" key={person.id}>
            <Avatar initials={person.initials} size={44} />
            <span style={TEXT}>
              <span style={STEP_TITLE}>{person.name}</span>
              <span style={CAPTION}>
                {person.role === "helper"
                  ? t("client.people.helperCaption", { phone: person.phone })
                  : person.phone}
              </span>
            </span>
            <span style={ROLE}>
              {person.role === "owner"
                ? t("client.people.role.owner")
                : t("client.people.role.helper")}
            </span>
          </HairlineRow>
        ))}
      </ul>
      {vm.viewer === "owner" ? (
        <div style={ACTIONS}>
          <ListRow
            icon="plus"
            caption={t("client.people.add.caption")}
            onClick={() => onAdd?.()}
          >
            {t("client.people.add.title")}
          </ListRow>
          <ListRow
            icon="pencil"
            caption={t("client.people.change.caption")}
            ruled={false}
            onClick={() => onChangeNumber?.()}
          >
            {t("client.people.change.title")}
          </ListRow>
        </div>
      ) : null}
    </PhoneShell>
  );
}
