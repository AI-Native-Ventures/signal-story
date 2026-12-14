import { t } from "@signal-story/i18n";
import { Button, Card, Table, isPlainLeftClick } from "@signal-story/ui";
import { ConnColumns, ConnDetailFrame, RuleList } from "./ConnDetail.tsx";
import type { ConnRule, ConnTile } from "./ConnDetail.vm.ts";
import type { ConnGitHubVm } from "./ConnGitHub.vm.ts";
import { ListPager } from "./ListPager.tsx";

// admin/ConnGitHub: Settings, Connections, GitHub. How the account is doing, what has been saved to the websites, and what
// agents may and may not do with it. Library components throughout; the frame is ConnDetail's.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ConnGitHubScreenProps = {
  vm: ConnGitHubVm;
  /** "Open on GitHub" was clicked: the parent opens the address in the browser. Called with the organisation's address. */
  onOpenExternal?: (url: string) => void;
  /** A row's History button, with the change's id. */
  onHistory?: (id: string) => void;
  onPrevious?: () => void;
  onNext?: () => void;
};

const RULES: readonly ConnRule[] = [
  { id: "makeStore", allowed: true },
  { id: "saveChanges", allowed: true },
  { id: "putLive", allowed: true, hasDetail: true },
  { id: "undo", allowed: true, hasDetail: true },
  { id: "delete", allowed: false, hasDetail: true },
].map(({ id, allowed, hasDetail }) => ({
  id,
  allowed,
  label: t(`connGithub.may.${id}.label`),
  ...(hasDetail ? { detail: t(`connGithub.may.${id}.detail`) } : {}),
}));

/** The organisation's page on GitHub. The name is encoded, so nothing in it can change the address. */
export function githubOrgUrl(org: string): string {
  return `https://github.com/${encodeURIComponent(org)}`;
}

function tilesOf(vm: ConnGitHubVm): ConnTile[] {
  const tiles: ConnTile[] = [
    {
      id: "org",
      label: t("connGithub.tiles.org"),
      value: vm.org,
      ...(vm.testRepo
        ? { caption: t("connGithub.tiles.testRepo", { name: vm.testRepo }) }
        : {}),
    },
  ];
  if (vm.websites) {
    tiles.push({
      id: "websites",
      label: t("connGithub.tiles.websites"),
      value: String(vm.websites.total),
      caption: t("connGithub.tiles.websitesNote", {
        live: vm.websites.live,
        previews: vm.websites.previews,
      }),
    });
  }
  if (vm.changesThisWeek !== undefined) {
    tiles.push({
      id: "changes",
      label: t("connGithub.tiles.changes"),
      value: String(vm.changesThisWeek),
    });
  }
  if (vm.rolledBack !== undefined) {
    tiles.push({
      id: "rolledBack",
      label: t("connGithub.tiles.rolledBack"),
      value: String(vm.rolledBack),
    });
  }
  return tiles;
}

/** Settings, Connections, GitHub. */
export function ConnGitHubScreen({
  vm,
  onOpenExternal,
  onHistory,
  onPrevious,
  onNext,
}: ConnGitHubScreenProps) {
  const changes = vm.changes;
  const url = vm.org ? githubOrgUrl(vm.org) : undefined;
  return (
    <ConnDetailFrame
      needsCount={vm.needsCount}
      title={t("connGithub.title")}
      status={vm.status}
      errorCode={vm.errorCode}
      actions={
        url ? (
          <Button
            size="admin-34"
            variant="secondary"
            href={url}
            onClick={(event) => {
              if (onOpenExternal && isPlainLeftClick(event)) {
                event.preventDefault();
                onOpenExternal(url);
              }
            }}
          >
            {t("connGithub.open")}
          </Button>
        ) : undefined
      }
      tiles={tilesOf(vm)}
    >
      <ConnColumns
        leftFlex="3 1 520px"
        rightFlex="2 1 320px"
        left={
          changes ? (
            <Card title={t("connGithub.changes.title")}>
              <Table
                label={t("connGithub.changes.title")}
                columns={[
                  { key: "website", header: t("connGithub.changes.website") },
                  { key: "change", header: t("connGithub.changes.change") },
                  { key: "by", header: t("connGithub.changes.by") },
                  { key: "when", header: t("connGithub.changes.when") },
                  {
                    key: "action",
                    header: t("connGithub.changes.action"),
                    align: "right",
                    hideHeader: true,
                  },
                ]}
                rows={changes.rows.map((row) => ({
                  id: row.id,
                  cells: {
                    website: <b>{row.website}</b>,
                    change: row.change,
                    by: row.by,
                    when: row.when,
                    action: (
                      <Button
                        size="admin-34"
                        variant="secondary"
                        onClick={() => onHistory?.(row.id)}
                      >
                        {t("connGithub.changes.history")}
                      </Button>
                    ),
                  },
                }))}
              />
              <ListPager
                from={changes.from}
                to={changes.to}
                total={changes.total}
                hasPrevious={changes.hasPrevious}
                hasNext={changes.hasNext}
                onPrevious={onPrevious}
                onNext={onNext}
              />
            </Card>
          ) : undefined
        }
        right={
          <Card title={t("connGithub.may.title")}>
            <RuleList rules={RULES} />
          </Card>
        }
      />
    </ConnDetailFrame>
  );
}
