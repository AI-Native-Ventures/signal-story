import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  Table,
  isPlainLeftClick,
} from "@signal-story/ui";
import { ConnColumns, ConnDetailFrame, RuleList } from "./ConnDetail.tsx";
import type { ConnRule, ConnTile } from "./ConnDetail.vm.ts";
import type {
  AddressState,
  CloudflareAddress,
  ConnCloudflareVm,
} from "./ConnCloudflare.vm.ts";
import { ListPager } from "./ListPager.tsx";

// admin/ConnCloudflare: Settings, Connections, Cloudflare. How the account is doing, the website addresses and where each one
// stands, and what agents may and may not do with it. Library components throughout; the frame is ConnDetail's.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ConnCloudflareScreenProps = {
  vm: ConnCloudflareVm;
  /** "Open on Cloudflare" was clicked: the parent opens the dashboard in the browser. */
  onOpenExternal?: (url: string) => void;
  /** A row's button (Open, Help him or Nudge), with the action and the address's id. */
  onAddress?: (action: CloudflareAddress["action"], id: string) => void;
  onPrevious?: () => void;
  onNext?: () => void;
};

/** Cloudflare's dashboard. */
export const CLOUDFLARE_DASHBOARD_URL = "https://dash.cloudflare.com";

const RULES: readonly ConnRule[] = [
  { id: "putLive", allowed: true },
  { id: "add", allowed: true },
  { id: "point", allowed: true },
  { id: "padlock", allowed: true },
  { id: "remove", allowed: false, detail: true },
  { id: "buy", allowed: false, detail: true },
].map(({ id, allowed, detail }) => ({
  id,
  allowed,
  label: t(`connCloudflare.may.${id}.label`),
  ...(detail ? { detail: t(`connCloudflare.may.${id}.detail`) } : {}),
}));

const STATE_TONE: Record<AddressState, BadgeTone> = {
  live: "success",
  pointing: "info",
  owner_must_change: "attention",
  waiting_for_login: "attention",
};

function stateText(row: CloudflareAddress): string {
  if (row.state === "pointing") {
    const hours = row.hoursLeft ?? 1;
    return t(
      hours === 1
        ? "connCloudflare.state.pointingHour"
        : "connCloudflare.state.pointingHours",
      { count: hours },
    );
  }
  return t(`connCloudflare.state.${row.state}`);
}

function tilesOf(vm: ConnCloudflareVm): ConnTile[] {
  const tiles: ConnTile[] = [];
  if (vm.hosted) {
    tiles.push({
      id: "hosted",
      label: t("connCloudflare.tiles.hosted"),
      value: String(vm.hosted.total),
      caption: t("connCloudflare.tiles.hostedNote", {
        live: vm.hosted.live,
        previews: vm.hosted.previews,
      }),
    });
  }
  if (vm.addressCount !== undefined) {
    tiles.push({
      id: "addresses",
      label: t("connCloudflare.tiles.addresses"),
      value: String(vm.addressCount),
    });
  }
  if (vm.waitingForOwner !== undefined) {
    tiles.push({
      id: "waiting",
      label: t("connCloudflare.tiles.waiting"),
      value: String(vm.waitingForOwner),
    });
  }
  if (vm.certificatesExpiring !== undefined) {
    tiles.push({
      id: "expiring",
      label: t("connCloudflare.tiles.expiring"),
      value: String(vm.certificatesExpiring),
    });
  }
  if (vm.zone && tiles.length === 0) {
    tiles.push({
      id: "zone",
      label: t("connCloudflare.tiles.zone"),
      value: vm.zone,
    });
  }
  return tiles;
}

/** Settings, Connections, Cloudflare. */
export function ConnCloudflareScreen({
  vm,
  onOpenExternal,
  onAddress,
  onPrevious,
  onNext,
}: ConnCloudflareScreenProps) {
  const addresses = vm.addresses;
  return (
    <ConnDetailFrame
      needsCount={vm.needsCount}
      title={t("connCloudflare.title")}
      status={vm.status}
      errorCode={vm.errorCode}
      actions={
        <Button
          size="admin-34"
          variant="secondary"
          href={CLOUDFLARE_DASHBOARD_URL}
          onClick={(event) => {
            if (onOpenExternal && isPlainLeftClick(event)) {
              event.preventDefault();
              onOpenExternal(CLOUDFLARE_DASHBOARD_URL);
            }
          }}
        >
          {t("connCloudflare.open")}
        </Button>
      }
      tiles={tilesOf(vm)}
    >
      <ConnColumns
        leftFlex="3 1 520px"
        rightFlex="2 1 320px"
        left={
          addresses ? (
            <Card title={t("connCloudflare.addresses.title")}>
              <Table
                label={t("connCloudflare.addresses.title")}
                columns={[
                  {
                    key: "address",
                    header: t("connCloudflare.addresses.address"),
                  },
                  {
                    key: "state",
                    header: t("connCloudflare.addresses.state"),
                    hideHeader: true,
                  },
                  {
                    key: "padlock",
                    header: t("connCloudflare.addresses.padlock"),
                  },
                  {
                    key: "action",
                    header: t("connCloudflare.addresses.action"),
                    align: "right",
                    hideHeader: true,
                  },
                ]}
                rows={addresses.rows.map((row) => ({
                  id: row.id,
                  cells: {
                    address: <b>{row.address}</b>,
                    state: (
                      <Badge tone={STATE_TONE[row.state]}>
                        {stateText(row)}
                      </Badge>
                    ),
                    padlock: t(`connCloudflare.padlock.${row.padlock}`),
                    action: (
                      <Button
                        size="admin-34"
                        variant="secondary"
                        onClick={() => onAddress?.(row.action, row.id)}
                      >
                        {t(`connCloudflare.action.${row.action}`)}
                      </Button>
                    ),
                  },
                }))}
              />
              <ListPager
                from={addresses.from}
                to={addresses.to}
                total={addresses.total}
                hasPrevious={addresses.hasPrevious}
                hasNext={addresses.hasNext}
                onPrevious={onPrevious}
                onNext={onNext}
              />
            </Card>
          ) : undefined
        }
        right={
          <Card title={t("connCloudflare.may.title")}>
            <RuleList rules={RULES} />
          </Card>
        }
      />
    </ConnDetailFrame>
  );
}
