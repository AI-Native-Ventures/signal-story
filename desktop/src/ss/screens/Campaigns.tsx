import { t } from "@signal-story/i18n";
import {
  AdminNav,
  Badge,
  type BadgeTone,
  Button,
  CardLink,
  FilterChip,
  isPlainLeftClick,
  PageTitle,
  ProgressBar,
  UnderlineTabs,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import {
  type CampaignCardVm,
  type CampaignFilter,
  type CampaignStatus,
  type CampaignsVm,
  FILTERS,
  filterCampaigns,
  statusCounts,
} from "./Campaigns.vm.ts";

// admin/Campaigns: Lead discovery, the Campaigns tab. Library components for the nav, tabs, chips, card link, badge and
// progress bar. The page frame is drawn here, not with AdminShell: that frame is 100vh tall (900 in the harness) and
// the board is its own 880 (the nav's height). The card's inner layout (name and badge, bar, three figures, date) is drawn here from tokens: it is
// used on this board only. Text has no library component yet, so it takes the type tokens.
const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: 860,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const MAIN: CSSProperties = {
  flex: "999 1 560px",
  minWidth: 0,
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-layout-admin-page-gap)",
  padding: "var(--ss-layout-admin-page-padding)",
  background: "var(--ss-color-page)",
};
const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
// The board draws the tab row 8 closer to the title than the page gap.
const TABS: CSSProperties = { marginTop: -8 };
const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const GRID: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const CELL: CSSProperties = {
  flex: "1 1 340px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
// The card link pads 12 all round; the board pads 12 14, so the inner box adds the 2.
const CARD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-14)",
  padding: "0 var(--ss-space-2)",
};
const TOP: CSSProperties = {
  display: "flex",
  alignItems: "flex-start",
  justifyContent: "space-between",
  gap: "var(--ss-space-10)",
};
const NAMES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-2)",
  minWidth: 0,
};
const NAME: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  lineHeight: "var(--ss-type-phone-strong-line-height)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const PLACE: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const PROGRESS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const FOUND: CSSProperties = {
  fontSize: "var(--ss-type-admin-chip-size)",
  fontWeight: "var(--ss-type-admin-chip-weight)",
  color: "var(--ss-color-muted)",
};
const FIGURES: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  paddingTop: "var(--ss-space-12)",
  borderTop: "var(--ss-border-hairline)",
};
const FIGURE: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const FIGURE_VALUE: CSSProperties = {
  fontSize: "var(--ss-type-stat-md-size)",
  fontWeight: "var(--ss-type-stat-md-weight)",
};
const CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};

const BADGE_TONE: Record<CampaignStatus, BadgeTone> = {
  finding: "success",
  paused: "attention",
  complete: "neutral",
};

function Figure({ value, caption }: { value: number; caption: string }) {
  return (
    <div style={FIGURE}>
      <span style={FIGURE_VALUE}>{value}</span>
      <span style={CAPTION}>{caption}</span>
    </div>
  );
}

function Card({
  campaign,
  onOpen,
}: {
  campaign: CampaignCardVm;
  onOpen?: (id: string) => void;
}) {
  return (
    <div style={CELL}>
      <CardLink
        surface="admin"
        href={`#campaign/${campaign.id}`}
        onClick={(event) => {
          if (!onOpen || !isPlainLeftClick(event)) return;
          event.preventDefault();
          onOpen(campaign.id);
        }}
      >
        <div style={CARD}>
          <div style={TOP}>
            <div style={NAMES}>
              <span style={NAME}>{campaign.name}</span>
              <span style={PLACE}>{campaign.place}</span>
            </div>
            <Badge tone={BADGE_TONE[campaign.status]}>
              {t(`campaigns.badge.${campaign.status}`)}
            </Badge>
          </div>
          <div style={PROGRESS}>
            <span style={FOUND}>
              {t("campaigns.found", {
                found: campaign.found,
                target: campaign.target,
              })}
            </span>
            <ProgressBar
              value={campaign.found}
              max={campaign.target}
              label={t("campaigns.foundLabel", { name: campaign.name })}
            />
          </div>
          <div style={FIGURES}>
            <Figure
              value={campaign.offersSent}
              caption={t("campaigns.stats.offersSent")}
            />
            <Figure
              value={campaign.saidBuildIt}
              caption={t("campaigns.stats.saidBuildIt")}
            />
            <Figure
              value={campaign.paying}
              caption={t("campaigns.stats.paying")}
            />
          </div>
          <span style={CAPTION}>
            {t(`campaigns.date.${campaign.status}`, {
              date: campaign.dateLabel,
            })}
          </span>
        </div>
      </CardLink>
    </div>
  );
}

/** Every discovery campaign as a card, with a status tab row that shows only that status. */
export function CampaignsScreen({
  vm,
  onOpen,
  onFilter,
}: {
  vm: CampaignsVm;
  onOpen?: (id: string) => void;
  onFilter?: (status: CampaignFilter) => void;
}) {
  const [filter, setFilter] = useState<CampaignFilter>(vm.filter);
  const counts = statusCounts(vm.campaigns);
  const shown = filterCampaigns(vm.campaigns, filter);
  return (
    <div style={ROOT}>
      <AdminNav active="leads" counts={{ needs: vm.needsCount }} />
      <main style={MAIN}>
        <div style={HEADER}>
          <PageTitle surface="admin">{t("campaigns.title")}</PageTitle>
          <div style={ACTIONS}>
            <Button size="admin-34" variant="secondary" href="#add-lead">
              {t("campaigns.addLead")}
            </Button>
            <Button size="admin-40" href="#new-campaign">
              {t("campaigns.newCampaign")}
            </Button>
          </div>
        </div>
        <div style={TABS}>
          <UnderlineTabs
            label={t("campaigns.tabs.label")}
            active="campaigns"
            items={[
              {
                id: "discover",
                label: t("campaigns.tabs.discover"),
                href: "#discover",
              },
              {
                id: "campaigns",
                label: t("campaigns.tabs.campaigns"),
                href: "#campaigns",
              },
              { id: "leads", label: t("campaigns.tabs.leads"), href: "#leads" },
            ]}
          />
        </div>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
        <div
          role="group"
          aria-label={t("campaigns.filter.label")}
          style={CHIPS}
        >
          {FILTERS.map((id) => (
            <FilterChip
              key={id}
              label={t(`campaigns.filter.${id}`)}
              count={counts[id]}
              selected={filter === id}
              onChange={() => {
                setFilter(id);
                onFilter?.(id);
              }}
            />
          ))}
        </div>
        <div style={GRID}>
          {shown.map((campaign) => (
            <Card key={campaign.id} campaign={campaign} onOpen={onOpen} />
          ))}
        </div>
      </main>
    </div>
  );
}
