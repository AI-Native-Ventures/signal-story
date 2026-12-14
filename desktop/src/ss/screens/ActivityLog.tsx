import { t } from "@signal-story/i18n";
import {
  Button,
  Card,
  ChoicePill,
  DropdownTrigger,
  SettingsLayout,
  Table,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import type { ActivityFilterKind, ActivityLogVm } from "./ActivityLog.vm.ts";

// admin/SettingsLog: Settings, Activity log. Who did what and when, newest first, three filters over it and Previous and
// Next under it. A filter opens its choices as a row of pills under the three (the boards draw no menu). Library
// components throughout; the frame is the library's SettingsLayout.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ActivityLogScreenProps = {
  vm: ActivityLogVm;
  /** A choice was picked in a filter. */
  onFilter?: (filter: ActivityFilterKind, choice: string) => void;
  onPrevious?: () => void;
  onNext?: () => void;
};

const KINDS: readonly ActivityFilterKind[] = ["who", "what", "when"];
const FILTER_LABEL: Record<ActivityFilterKind, string> = {
  who: "admin.activity-log.filters.who",
  what: "admin.activity-log.filters.what",
  when: "admin.activity-log.filters.when",
};

const FILTERS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const CHOICES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const BAR: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const BUTTONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };

/** Settings, Activity log. */
export function ActivityLogScreen({
  vm,
  onFilter,
  onPrevious,
  onNext,
}: ActivityLogScreenProps) {
  const [open, setOpen] = useState<ActivityFilterKind | null>(null);
  const current = (kind: ActivityFilterKind) => {
    const filter = vm.filters[kind];
    return (
      filter.options.find((option) => option.id === filter.value)?.label ?? ""
    );
  };
  const rows = vm.rows.map((row) => ({
    id: row.id,
    cells: { when: row.when, who: row.who, did: row.did, on: row.on },
  }));
  const range =
    vm.range.total === undefined
      ? t("admin.activity-log.pager.showing", {
          from: vm.range.from,
          to: vm.range.to,
        })
      : t("admin.activity-log.pager.showingOf", {
          from: vm.range.from,
          to: vm.range.to,
          total: vm.range.total,
        });
  return (
    <SettingsLayout
      active="log"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("admin.activity-log.title")}
    >
      <Card>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
        <div
          style={FILTERS}
          role="group"
          aria-label={t("admin.activity-log.filters.label")}
        >
          {KINDS.map((kind) => (
            <DropdownTrigger
              key={kind}
              open={open === kind}
              loading={false}
              onClick={() => setOpen(open === kind ? null : kind)}
            >
              {current(kind)}
            </DropdownTrigger>
          ))}
        </div>
        {open ? (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw
          <div role="group" aria-label={t(FILTER_LABEL[open])} style={CHOICES}>
            {vm.filters[open].options.map((option) => (
              <ChoicePill
                key={option.id || "all"}
                surface="admin"
                selected={vm.filters[open].value === option.id}
                onChange={() => {
                  setOpen(null);
                  if (option.id !== vm.filters[open].value)
                    onFilter?.(open, option.id);
                }}
              >
                {option.label}
              </ChoicePill>
            ))}
          </div>
        ) : null}
        {vm.rows.length === 0 && !vm.loading ? (
          <p role="status">{t("admin.activity-log.empty")}</p>
        ) : (
          <div aria-busy={vm.loading ? "true" : undefined}>
            <Table
              label={t("admin.activity-log.tableLabel")}
              columns={[
                { key: "when", header: t("admin.activity-log.columns.when") },
                { key: "who", header: t("admin.activity-log.columns.who") },
                { key: "did", header: t("admin.activity-log.columns.did") },
                { key: "on", header: t("admin.activity-log.columns.on") },
              ]}
              rows={rows}
            />
          </div>
        )}
        <div style={BAR}>
          <span>{range}</span>
          <div style={BUTTONS}>
            <Button
              size="admin-34"
              variant="secondary"
              disabled={!vm.hasPrevious}
              onClick={() => onPrevious?.()}
            >
              {t("admin.activity-log.pager.previous")}
            </Button>
            <Button
              size="admin-34"
              variant="secondary"
              disabled={!vm.hasNext}
              onClick={() => onNext?.()}
            >
              {t("admin.activity-log.pager.next")}
            </Button>
          </div>
        </div>
      </Card>
    </SettingsLayout>
  );
}
