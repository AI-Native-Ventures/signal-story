import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  ChoicePill,
  NumberField,
  SettingRow,
  Switch,
  Table,
  WithUnit,
  navigateClick,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useId } from "react";
import { useSyncedState } from "../../screens/useSyncedState.ts";
import { BrowserShell } from "../BrowserShell.tsx";
import { FactRows } from "../FactRows.tsx";
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import {
  type AgentsMay,
  type SiteRowVm,
  type SitesPatch,
  type SitesVm,
  type TrustScope,
  parseApprovals,
} from "./SitesScreen.vm.ts";

// admin/BrowserSites: the sites the agents use (signed in on this computer, and those that need no sign-in), the client pages
// reached through Signal Story's own Meta account, how trust is earned, and where sign-ins live. Library parts and tokens only
// (scripts/ss-screen-rules.mjs).

const MAY_TONE: Record<AgentsMay, BadgeTone> = {
  prepare_you_approve: "attention",
  buy_from_balance: "success",
  read_only: "neutral",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const COLUMN: CSSProperties = {
  flex: "1 1 340px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

export type SitesScreenProps = {
  vm: SitesVm;
  /** Called with each valid change to how trust is earned, as it is made. A value that is not valid is not sent. */
  onChange?: (patch: SitesPatch) => void;
  /** "Add a site". */
  onAddSite?: () => void;
  /** A plain left click on a site's Open. A Cmd, Ctrl or Shift click opens its link in a new tab. */
  onOpenSite?: (id: string, event: MouseEvent<HTMLElement>) => void;
  /** A plain left click on "See each client". */
  onSeeClients?: (event: MouseEvent<HTMLElement>) => void;
  /** "Sign out" of every site on this computer. */
  onSignOutAll?: () => void;
};

function hourly(value: number | null): string {
  return value === null ? t("p6.browserSites.noLimit") : String(value);
}

export function SitesScreen({
  vm,
  onChange,
  onAddSite,
  onOpenSite,
  onSeeClients,
  onSignOutAll,
}: SitesScreenProps) {
  const ids = useId();
  const trust = vm.earnTrust;
  const [approvals, setApprovals] = useSyncedState(
    String(trust.afterApprovals),
  );
  const [scope, setScope] = useSyncedState<TrustScope>(trust.scope);
  const [oneMistake, setOneMistake] = useSyncedState(
    trust.oneMistakeTakesItBack,
  );
  const parsed = parseApprovals(approvals);
  const approvalsError =
    parsed === undefined ? t("p6.browserSites.errors.approvals") : undefined;

  const siteRow = (site: SiteRowVm, signedIn: boolean) => ({
    id: site.id,
    cells: {
      site: <b>{site.label}</b>,
      ...(signedIn
        ? {
            as: site.signedInAs ?? "",
            signIn: site.signIn ? (
              <Badge tone="success" inline>
                {t(`p6.browserSites.signIn.${site.signIn}`)}
              </Badge>
            ) : null,
          }
        : {}),
      usedBy: site.usedBy,
      may: (
        <Badge tone={MAY_TONE[site.agentsMay]} inline>
          {t(`p6.browserSites.may.${site.agentsMay}`)}
        </Badge>
      ),
      hourly: hourly(site.hourly),
      ...(signedIn
        ? {
            open: (
              <Button
                size="admin-34"
                variant="secondary"
                href={`#browser/sites/${site.id}`}
                onClick={navigateClick(site.id, onOpenSite)}
              >
                {t("p6.browserSites.open")}
                <VisuallyHidden>{site.label}</VisuallyHidden>
              </Button>
            ),
          }
        : {}),
    },
  });

  return (
    <BrowserShell
      needsCount={vm.needsCount}
      tabs={vm.tabs}
      active="sites"
      actions={
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => onAddSite?.()}
        >
          {t("p6.browserSites.add")}
        </Button>
      }
    >
      <Card title={t("p6.browserSites.signedInTitle")}>
        <Table
          label={t("p6.browserSites.signedInTitle")}
          columns={[
            {
              key: "site",
              header: t("p6.browserSites.columns.site"),
              rowHeader: true,
            },
            { key: "as", header: t("p6.browserSites.columns.signedInAs") },
            { key: "signIn", header: t("p6.browserSites.columns.signIn") },
            { key: "usedBy", header: t("p6.browserSites.columns.usedBy") },
            { key: "may", header: t("p6.browserSites.columns.may") },
            {
              key: "hourly",
              header: t("p6.browserSites.columns.hourly"),
              align: "right",
            },
            {
              key: "open",
              header: t("p6.browserSites.columns.open"),
              hideHeader: true,
              align: "right",
            },
          ]}
          rows={vm.signedIn.map((site) => siteRow(site, true))}
        />
      </Card>
      <Card title={t("p6.browserSites.noSignInTitle")}>
        <Table
          label={t("p6.browserSites.noSignInTitle")}
          columns={[
            {
              key: "site",
              header: t("p6.browserSites.columns.site"),
              rowHeader: true,
            },
            { key: "usedBy", header: t("p6.browserSites.columns.usedBy") },
            { key: "may", header: t("p6.browserSites.columns.may") },
            {
              key: "hourly",
              header: t("p6.browserSites.columns.hourly"),
              align: "right",
            },
          ]}
          rows={vm.noSignIn.map((site) => siteRow(site, false))}
        />
      </Card>
      <div style={COLUMNS}>
        <div style={COLUMN}>
          <Card title={t("p6.browserSites.clientPages.title")}>
            <FactRows
              rows={[
                {
                  id: "through",
                  label: t("p6.browserSites.clientPages.through"),
                  value: t("p6.browserSites.clientPages.throughValue"),
                },
                {
                  id: "facebook",
                  label: t("p6.browserSites.clientPages.facebook"),
                  value: vm.clientPages.facebookPages,
                },
                {
                  id: "instagram",
                  label: t("p6.browserSites.clientPages.instagram"),
                  value: t("p6.browserSites.clientPages.instagramValue", {
                    have: vm.clientPages.instagram.have,
                    of: vm.clientPages.instagram.of,
                  }),
                },
                {
                  id: "passwords",
                  label: t("p6.browserSites.clientPages.passwords"),
                  value: t(
                    `p6.browserSites.clientPages.passwordsHeld.${vm.clientPages.passwordsHeld}`,
                  ),
                },
              ]}
            />
            <div>
              <Button
                size="admin-34"
                variant="secondary"
                href="#clients/accounts"
                onClick={navigateClick("clients", (_id, event) =>
                  onSeeClients?.(event),
                )}
              >
                {t("p6.browserSites.clientPages.seeEach")}
              </Button>
            </div>
          </Card>
        </div>
        <div style={COLUMN}>
          <Card title={t("p6.browserSites.trust.title")}>
            <div style={LIST}>
              <SettingRow
                labelId={`${ids}-after`}
                label={t("p6.browserSites.trust.after")}
              >
                <WithUnit unit={t("p6.browserSites.trust.afterUnit")}>
                  <NumberField
                    ariaLabel={t("p6.browserSites.trust.afterLabel")}
                    value={approvals}
                    error={approvalsError}
                    onChange={(value) => {
                      setApprovals(value);
                      const next = parseApprovals(value);
                      if (next !== undefined && next !== trust.afterApprovals) {
                        onChange?.({ earnTrust: { afterApprovals: next } });
                      }
                    }}
                  />
                </WithUnit>
              </SettingRow>
              <SettingRow
                labelId={`${ids}-only`}
                label={t("p6.browserSites.trust.only")}
              >
                {/* biome-ignore lint/a11y/useSemanticElements: a row of choice pills, not a form group */}
                <div style={PILLS} role="group" aria-labelledby={`${ids}-only`}>
                  {(["scheduling", "anything"] as const).map((value) => (
                    <ChoicePill
                      key={value}
                      surface="admin"
                      selected={scope === value}
                      onChange={(on) => {
                        // One of the two is always picked: pressing the picked one keeps it.
                        if (!on || scope === value) return;
                        setScope(value);
                        onChange?.({ earnTrust: { scope: value } });
                      }}
                    >
                      {t(`p6.browserSites.trust.scope.${value}`)}
                    </ChoicePill>
                  ))}
                </div>
              </SettingRow>
              <SettingRow
                labelId={`${ids}-mistake`}
                label={t("p6.browserSites.trust.mistake")}
              >
                <Switch
                  surface="admin"
                  checked={oneMistake}
                  onChange={(on) => {
                    setOneMistake(on);
                    onChange?.({ earnTrust: { oneMistakeTakesItBack: on } });
                  }}
                  labelledBy={`${ids}-mistake`}
                />
              </SettingRow>
            </div>
          </Card>
        </div>
        <div style={COLUMN}>
          <Card title={t("p6.browserSites.live.title")}>
            <FactRows
              rows={[
                {
                  id: "kept",
                  label: t("p6.browserSites.live.kept"),
                  value: t(`p6.browserSites.live.keptValue.${vm.signInsLive}`),
                },
                {
                  id: "others",
                  label: t("p6.browserSites.live.others"),
                  value: t("p6.browserSites.live.othersValue"),
                },
                {
                  id: "signout",
                  label: t("p6.browserSites.live.signOut"),
                  value: (
                    <Button
                      size="admin-34"
                      variant="secondary"
                      onClick={() => onSignOutAll?.()}
                    >
                      {t("p6.browserSites.live.signOutButton")}
                    </Button>
                  ),
                },
                {
                  id: "read",
                  label: t("p6.browserSites.live.read"),
                  value: t(
                    `p6.browserSites.live.readValue.${vm.agentsCanReadPasswords}`,
                  ),
                },
              ]}
            />
          </Card>
        </div>
      </div>
    </BrowserShell>
  );
}
