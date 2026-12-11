import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Button,
  Card,
  FilterChip,
  MediaCard,
  PageTitle,
  ProgressBar,
  SearchField,
  Segmented,
  SectionTitle,
  TextLink,
  UnderlineTabs,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useState } from "react";
import type {
  DiscoveryFilter,
  DiscoveryHomeVm,
  DiscoveryIndustry,
  DiscoveryResume,
} from "./DiscoveryHome.vm.ts";

// admin/Leads: the Lead discovery home. Everything here is a library component except four arrangements the boards draw
// once and no component covers (the page rows, the resume strip, the industry grid and the dark selection bar), which
// are built from tokens and literal layout sizes. Scanned by tools/pixel/ss-screen-rules.mjs.

export type DiscoveryHomeScreenProps = {
  vm: DiscoveryHomeVm;
  /** Adds or removes a business type from the selection (the Industry page drives it; this screen shows the result). */
  onToggleType?: (id: string) => void;
  /** "Find prospects": the ids of the selected business types. Not called at 0 selected. */
  onFindProspects?: (ids: string[]) => void;
  /** A plain click on an industry card. Without it the card is an ordinary link. */
  onOpenIndustry?: (id: string) => void;
  /** A plain click on a campaign card. Without it the card is an ordinary link. */
  onOpenCampaign?: (id: string) => void;
  /** "View selection". */
  onViewSelection?: () => void;
};

const ROUTES = {
  discover: "/discovery",
  campaigns: "/discovery/campaigns",
  newCampaign: "/discovery/campaigns/new",
  leads: "/discovery/leads",
  addLead: "/discovery/leads/add",
  industry: (id: string) => `/discovery/industry/${id}`,
  campaign: (id: string) => `/discovery/campaigns/${id}`,
};

/** The industries sprite holds one 8:5 picture per industry, six to a row, in this order. */
const COVER_ORDER = [
  "agriculture",
  "forestry",
  "fishing-aquaculture",
  "food-beverage",
  "manufacturing",
  "chemicals-materials",
  "mining",
  "energy",
  "water-waste-environment",
  "construction-trades",
  "home-garden",
  "furniture",
  "real-estate",
  "facilities-property-services",
  "automotive",
  "transportation-logistics",
  "aviation",
  "maritime",
  "aerospace-defense",
  "technology-software",
  "ai-data",
  "hardware-electronics",
  "telecoms",
  "media-publishing",
  "arts-entertainment",
  "gaming-gambling",
  "marketing-advertising",
  "professional-services",
  "legal",
  "accounting-tax",
  "finance-investment",
  "insurance",
  "hr-recruitment",
  "business-support",
  "healthcare",
  "pharmaceuticals-biotech",
  "care-social-services",
  "education-training",
  "hospitality-accommodation",
  "travel-tourism",
  "events-weddings",
  "sports-recreation",
  "beauty-wellness",
  "fashion-accessories",
  "pets-animal-services",
  "retail",
  "wholesale-distribution",
  "ecommerce",
  "rental-leasing",
  "repair-personal-services",
  "security-investigation",
];
const SPRITE_COLUMNS = 6;
/** One picture is the card's width wide and 62.5% of that high, so a row of the sprite is 62.5% down. */
const SPRITE_ROW = 62.5;
const SPRITE = new URL(
  "../../../../packages/ui/assets/images/industries-sprite.jpg",
  import.meta.url,
).href;

function Cover({ id }: { id: string }) {
  const at = COVER_ORDER.indexOf(id);
  if (at < 0) return null;
  const column = at % SPRITE_COLUMNS;
  const row = Math.floor(at / SPRITE_COLUMNS);
  return (
    <img
      src={SPRITE}
      alt=""
      draggable={false}
      style={{
        display: "block",
        width: `${SPRITE_COLUMNS * 100}%`,
        maxWidth: "none",
        marginLeft: `${-column * 100}%`,
        marginTop: `${-row * SPRITE_ROW}%`,
      }}
    />
  );
}

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
// The resume card is not the library's admin card link (12 all round, gap 6): the board draws 12 14 with a gap of 10, once.
const RESUME_CARD: CSSProperties = {
  boxSizing: "border-box",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
  padding: "var(--ss-space-12) var(--ss-space-14)",
  border: "var(--ss-border-hairline)",
  borderRadius: "var(--ss-radius-12)",
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  textDecoration: "none",
};
// Empty cells that keep the last row's cards as wide as the others, as the board does (a grid rounds the widths differently).
const FILLERS = [1, 2, 3, 4];
const LIST: CSSProperties = { margin: 0, padding: 0, listStyle: "none" };

/** A plain left click goes to the screen's handler instead of the link; a modified click opens the link in a new tab. */
function handle(callback: (() => void) | undefined) {
  return (event: MouseEvent<HTMLElement>) => {
    if (callback === undefined || !isPlainLeftClick(event)) return;
    event.preventDefault();
    callback();
  };
}

function Resume({
  items,
  onOpen,
}: {
  items: DiscoveryResume[];
  onOpen?: (id: string) => void;
}) {
  return (
    <ul
      aria-label={t("discovery.home.resume.title")}
      style={{
        ...LIST,
        display: "flex",
        flexWrap: "wrap",
        gap: "var(--ss-space-12)",
      }}
    >
      {items.map((item) => (
        <li
          key={item.id}
          style={{ flex: "1 1 280px", minWidth: 0, display: "grid" }}
        >
          <a
            href={ROUTES.campaign(item.id)}
            style={RESUME_CARD}
            onClick={handle(onOpen && (() => onOpen(item.id)))}
          >
            <span
              style={{
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                gap: "var(--ss-space-8)",
              }}
            >
              <span
                style={{
                  fontSize: "var(--ss-type-card-title-size)",
                  fontWeight: "var(--ss-type-card-title-weight)",
                }}
              >
                {item.name}
              </span>
              <span style={{ flex: "none", display: "flex" }}>
                <Badge tone={item.state === "paused" ? "attention" : "success"}>
                  {t(
                    item.state === "paused"
                      ? "discovery.home.resume.paused"
                      : "discovery.home.resume.finding",
                  )}
                </Badge>
              </span>
            </span>
            <span
              style={{
                fontSize: "var(--ss-type-admin-caption-size)",
                color: "var(--ss-color-muted)",
              }}
            >
              {t("discovery.home.resume.line", {
                place: item.place,
                line: item.line,
              })}
            </span>
            <ProgressBar
              value={item.found}
              max={item.target}
              label={t("discovery.home.resume.bar", {
                name: item.name,
                line: item.line,
              })}
            />
          </a>
        </li>
      ))}
    </ul>
  );
}

const FILTERS: {
  id: DiscoveryFilter;
  label: string;
  count: (vm: DiscoveryHomeVm) => number;
}[] = [
  {
    id: "all",
    label: "discovery.home.industries.chipAll",
    count: (vm) => vm.counts.all,
  },
  {
    id: "fits_now",
    label: "discovery.home.industries.chipFits",
    count: (vm) => vm.counts.fitsNow,
  },
  {
    id: "later",
    label: "discovery.home.industries.chipLater",
    count: (vm) => vm.counts.later,
  },
];

const shows = (filter: DiscoveryFilter, industry: DiscoveryIndustry) =>
  filter === "all" || (filter === "fits_now") === industry.fitsNow;

function Industries({
  vm,
  filter,
  onFilter,
  onOpen,
}: {
  vm: DiscoveryHomeVm;
  filter: DiscoveryFilter;
  onFilter: (filter: DiscoveryFilter) => void;
  onOpen?: (id: string) => void;
}) {
  return (
    <>
      <div style={{ ...ROW, flexWrap: "wrap" }}>
        <SectionTitle>{t("discovery.home.industries.title")}</SectionTitle>
        <fieldset
          aria-label={t("discovery.home.industries.filter")}
          style={{
            margin: 0,
            padding: 0,
            border: 0,
            minWidth: 0,
            display: "flex",
            flexWrap: "wrap",
            gap: "var(--ss-space-8)",
          }}
        >
          {FILTERS.map((chip) => (
            <FilterChip
              key={chip.id}
              label={t(chip.label)}
              count={chip.count(vm)}
              selected={filter === chip.id}
              onChange={() => onFilter(chip.id)}
            />
          ))}
        </fieldset>
      </div>
      <ul
        aria-label={t("discovery.home.industries.title")}
        style={{
          ...LIST,
          display: "flex",
          flexWrap: "wrap",
          gap: "var(--ss-space-12)",
        }}
      >
        {vm.industries
          .filter((industry) => shows(filter, industry))
          .map((industry) => (
            <li
              key={industry.id}
              style={{ flex: "1 1 200px", minWidth: 0, display: "grid" }}
            >
              <MediaCard
                href={ROUTES.industry(industry.id)}
                photo={<Cover id={industry.id} />}
                badge={
                  industry.fitsNow
                    ? {
                        tone: "success",
                        label: t("discovery.home.industries.badge"),
                      }
                    : undefined
                }
                title={industry.name}
                subtitle={t(
                  industry.typeCount === 1
                    ? "discovery.home.industries.typeOne"
                    : "discovery.home.industries.typeMany",
                  { count: industry.typeCount },
                )}
                onClick={handle(onOpen && (() => onOpen(industry.id)))}
              />
            </li>
          ))}
        {FILLERS.map((n) => (
          <li
            key={n}
            aria-hidden="true"
            style={{ flex: "1 1 200px", minWidth: 0 }}
          />
        ))}
      </ul>
    </>
  );
}

function SelectionBar({
  selected,
  onFind,
  onView,
}: {
  selected: DiscoveryHomeVm["selected"];
  onFind?: () => void;
  onView?: () => void;
}) {
  const count = selected.length;
  const none = count === 0;
  return (
    <section
      aria-label={t("discovery.home.selection.label")}
      style={{
        ...ROW,
        padding: "var(--ss-space-14) var(--ss-space-18)",
        borderRadius: "var(--ss-radius-14)",
        background: "var(--ss-color-ink)",
        color: "var(--ss-color-surface)",
      }}
    >
      <span
        style={{
          fontSize: "var(--ss-type-admin-item-size)",
          fontWeight: "var(--ss-type-admin-item-weight)",
        }}
      >
        {none ? (
          t("discovery.home.selection.none")
        ) : (
          <>
            <b>
              {t(
                count === 1
                  ? "discovery.home.selection.one"
                  : "discovery.home.selection.many",
                { count },
              )}
            </b>{" "}
            {selected.map((type) => type.name).join(", ")}
          </>
        )}
      </span>
      <div style={{ display: "flex", gap: "var(--ss-space-10)" }}>
        <Button
          size="admin-40"
          variant="onDark"
          disabled={none}
          onClick={onView}
        >
          {t("discovery.home.selection.view")}
        </Button>
        <Button
          size="admin-40"
          href={ROUTES.newCampaign}
          disabled={none}
          onClick={handle(onFind)}
        >
          {t("discovery.home.selection.find")}
        </Button>
      </div>
    </section>
  );
}

/** Lead discovery home: find industries and business types, pick up a campaign, and start one from a selection. */
export function DiscoveryHomeScreen({
  vm,
  onFindProspects,
  onOpenIndustry,
  onOpenCampaign,
  onViewSelection,
}: DiscoveryHomeScreenProps) {
  const [filter, setFilter] = useState<DiscoveryFilter>(vm.filter);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("businesses");
  return (
    <AdminShell
      nav={<AdminNav active="leads" counts={{ needs: vm.needsCount }} />}
    >
      <div style={{ ...ROW, gap: "var(--ss-space-16)" }}>
        <PageTitle surface="admin">{t("discovery.home.title")}</PageTitle>
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "var(--ss-space-10)",
          }}
        >
          <Button size="admin-34" variant="secondary" href={ROUTES.addLead}>
            {t("discovery.home.addLead")}
          </Button>
          <Button size="admin-40" href={ROUTES.newCampaign}>
            {t("discovery.home.newCampaign")}
          </Button>
        </div>
      </div>
      <div style={{ marginTop: "calc(var(--ss-space-8) * -1)" }}>
        <UnderlineTabs
          label={t("discovery.home.tabs.label")}
          active="discover"
          items={[
            {
              id: "discover",
              label: t("discovery.home.tabs.discover"),
              href: ROUTES.discover,
            },
            {
              id: "campaigns",
              label: t("discovery.home.tabs.campaigns"),
              href: ROUTES.campaigns,
            },
            {
              id: "leads",
              label: t("discovery.home.tabs.leads"),
              href: ROUTES.leads,
            },
          ]}
        />
      </div>
      <Card title={t("discovery.home.find.title")}>
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "var(--ss-space-12)",
            paddingTop: "var(--ss-space-4)",
          }}
        >
          <div style={{ flex: "1 1 360px", display: "grid" }}>
            <SearchField
              size={48}
              ariaLabel={t("discovery.home.find.label")}
              placeholder={t("discovery.home.find.placeholder", {
                industries: vm.counts.all,
                types: vm.typeTotal,
              })}
              value={query}
              onChange={setQuery}
            />
          </div>
          <Segmented
            surface="admin"
            wide
            label={t("discovery.home.find.kind")}
            value={kind}
            onChange={setKind}
            options={[
              {
                value: "businesses",
                label: t("discovery.home.find.businesses"),
              },
              { value: "people", label: t("discovery.home.find.people") },
            ]}
          />
        </div>
      </Card>
      <div style={ROW}>
        <SectionTitle>{t("discovery.home.resume.title")}</SectionTitle>
        <TextLink href={ROUTES.campaigns}>
          {t("discovery.home.resume.all")}
        </TextLink>
      </div>
      <Resume items={vm.resume} onOpen={onOpenCampaign} />
      <Industries
        vm={vm}
        filter={filter}
        onFilter={setFilter}
        onOpen={onOpenIndustry}
      />
      <SelectionBar
        selected={vm.selected}
        onFind={
          onFindProspects &&
          (() => onFindProspects(vm.selected.map((type) => type.id)))
        }
        onView={onViewSelection}
      />
    </AdminShell>
  );
}
