import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  PhoneShell,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import type { OfferAddon, OfferMoreSend, OfferMoreVm } from "./OfferMore.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { DetailPanel, TitleBlock } from "./TeamParts.tsx";
import { formatDay, formatMonth } from "./formatDay.ts";
import { formatRand } from "./formatRand.ts";

const OPTIONS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const PRICE: CSSProperties = {
  flex: "none",
  fontSize: "var(--ss-type-phone-strong-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
  color: "var(--ss-color-ink)",
};

/**
 * An add-on's name: the portal's own words for its code when it has them (so the name can be translated later), else
 * the server's name for that add-on, so a new add-on still shows a name instead of failing.
 */
export function addonName(addon: OfferAddon): string {
  try {
    return t(`entrepreneur.offer-more.addon.${addon.code}`);
  } catch {
    return addon.name;
  }
}

/** "8 to 25 December" inside one month, "28 November to 25 December" across two. Plain dates in. */
export function periodText(from: string, to: string): string {
  if (from.slice(0, 7) === to.slice(0, 7)) {
    return t("entrepreneur.offer-more.periodSameMonth", {
      from: Number(from.slice(8, 10)),
      to: Number(to.slice(8, 10)),
      month: formatMonth(to),
    });
  }
  return t("entrepreneur.offer-more.period", {
    from: formatDay(from),
    to: formatDay(to),
  });
}

export type OfferMoreScreenProps = {
  vm: OfferMoreVm;
  /** "Send it to her in the chat" was tapped, with the add-on on screen as picked. */
  onSend?: (body: OfferMoreSend) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/OfferMore: pick one add-on, see what it earns her and what the client pays, send it in the chat. */
export function OfferMoreScreen({
  vm,
  onSend,
  onNavigate,
}: OfferMoreScreenProps) {
  const [picked, setPicked] = useState<string | null>(null);
  // The pick is derived: a pick that is no longer in the list (the server changed it) falls back to the server's own.
  const addon: OfferAddon | undefined =
    vm.addons.find((a) => a.code === picked) ??
    vm.addons.find((a) => a.code === vm.selected) ??
    vm.addons[0];
  const backPath = `${TEAM_PATHS.clients}/${vm.businessId}`;
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={backPath}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            disabled={addon === undefined}
            onClick={() => {
              if (addon !== undefined)
                onSend?.({ kind: "offer_more", addon: addon.code });
            }}
          >
            {t("entrepreneur.offer-more.send")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.offer-more.title", { name: vm.ownerFirstName })}
        lede={t("entrepreneur.offer-more.lede", {
          amount: formatRand(vm.paysCents),
        })}
      />
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings borders and a legend the board does not draw */}
      <div
        style={OPTIONS}
        role="group"
        aria-label={t("entrepreneur.offer-more.group")}
      >
        {vm.addons.map((a) => (
          <ChoiceCard
            key={a.code}
            selected={a.code === addon?.code}
            onChange={() => setPicked(a.code)}
          >
            <ChoiceCardText
              title={addonName(a)}
              detail={t("entrepreneur.offer-more.earn", {
                amount: formatRand(a.earnMoreCents),
              })}
            />
            <span style={PRICE}>{formatRand(a.priceCents)}</span>
          </ChoiceCard>
        ))}
      </div>
      {addon === undefined ? null : (
        <DetailPanel
          rows={[
            {
              id: "today",
              label: t("entrepreneur.offer-more.today"),
              value: t("entrepreneur.offer-more.todayValue", {
                amount: formatRand(addon.firstPayment.cents),
                period: periodText(
                  addon.firstPayment.from,
                  addon.firstPayment.to,
                ),
              }),
            },
            {
              id: "then",
              label: t("entrepreneur.offer-more.thenFrom", {
                day: formatDay(addon.then.from),
              }),
              value: t("entrepreneur.offer-more.perMonth", {
                amount: formatRand(addon.then.cents),
              }),
            },
          ]}
        />
      )}
    </PhoneShell>
  );
}
