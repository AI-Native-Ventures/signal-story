import { t } from "@signal-story/i18n";
import { useEffect, useRef, useState } from "react";
import { ActivityLogScreen } from "../screens/ActivityLog.tsx";
import type {
  ActivityFilterKind,
  ActivityLogVm,
} from "../screens/ActivityLog.vm.ts";
import { SettingsFailed, SettingsLoading } from "./SettingsFailed.tsx";
import { useSettingsServices } from "./SettingsServices.tsx";
import {
  ACTIVITY_ACTIONS,
  AGENT_SLUGS,
  WHEN_CHOICES,
  didText,
  fromOf,
  namesOf,
  rowOf,
} from "./activityVm.ts";
import { isForbidden, isSignedOut } from "./errors.ts";
import type { ActivityPageData, AdminRowData } from "./types.ts";
import { useLoad } from "./useLoad.ts";

// Settings, Activity log, connected to the relay: three filters, keyset pages. Next asks for the page the relay's `next`
// marker points at; Previous goes back to a marker already seen. Changing a filter starts again from the first page.
// The relay does not count lines, so the range says "1 to 50" and never "of 412".

export type ActivityLogPageProps = {
  /** The clock, for "Today" and "Yesterday" and the "last 7 days" filter. The app passes none. */
  now?: () => Date;
};

type Filters = { who: string; what: string; when: string };
type Page = { cursor?: string; start: number };

const capital = (text: string) => text[0]?.toUpperCase() + text.slice(1);

export function ActivityLogPage({
  now = () => new Date(),
}: ActivityLogPageProps) {
  const services = useSettingsServices();
  const api = services?.api;
  const [filters, setFilters] = useState<Filters>({
    who: "",
    what: "",
    when: "7",
  });
  // The "from" instant of the "when" filter is fixed when the filter is picked, so the pages of one filter agree.
  const [from, setFrom] = useState(() => fromOf("7", now()));
  const [pages, setPages] = useState<Page[]>([{ start: 0 }]);
  const people = useRef<{ me: string; admins: AdminRowData[] } | undefined>(
    undefined,
  );
  // The page last read, kept on screen while the next one loads (so the range never flashes "0 to 0").
  const lastPage = useRef<ActivityPageData | undefined>(undefined);
  const current = pages[pages.length - 1] ?? { start: 0 };

  const { value, reload } = useLoad(
    async () => {
      if (!api) throw new Error("no services");
      if (!people.current) {
        const [me, admins] = await Promise.all([api.me(), api.admins()]);
        people.current = { me: me.id, admins: admins.admins };
      }
      const page: ActivityPageData = await api.activity({
        who: filters.who || undefined,
        what: filters.what || undefined,
        from,
        cursor: current.cursor,
      });
      return { page, ...people.current };
    },
    JSON.stringify([filters, from, current.cursor]),
  );

  // A signed-out load hands over once, from an effect, never during render.
  const loadSignedOut = value.state === "failed" && isSignedOut(value.error);
  useEffect(() => {
    if (loadSignedOut) services?.onSignedOut();
  }, [loadSignedOut, services]);
  // Retrying re-reads the people too: a name learned on the first load may have changed since.
  const reloadPage = () => {
    people.current = undefined;
    void reload();
  };

  if (!api) return null;
  if (loadSignedOut) return null;
  if (value.state === "failed")
    return (
      <SettingsFailed
        active="log"
        heading={t("admin.activity-log.title")}
        message={
          isForbidden(value.error)
            ? t("admin.activity-log.errors.notAllowed")
            : t("admin.activity-log.errors.loadFailed")
        }
        retryLabel={t("admin.activity-log.errors.retry")}
        // A 403 will not heal by retrying, so no Try again is offered for it.
        onRetry={isForbidden(value.error) ? undefined : () => reloadPage()}
      />
    );
  if (value.state === "loading" && !people.current)
    return (
      <SettingsLoading
        active="log"
        heading={t("admin.activity-log.title")}
        label={t("admin.activity-log.errors.loading")}
      />
    );

  if (value.state === "ready") lastPage.current = value.data.page;
  const loaded = value.state === "ready" ? value.data : undefined;
  const shownPage =
    value.state === "ready" ? value.data.page : lastPage.current;
  const meId = people.current?.me ?? "";
  const admins = people.current?.admins ?? [];
  const names = namesOf(meId, admins);
  const rows = shownPage
    ? shownPage.rows.map((r) => rowOf(r, names, now()))
    : [];

  const whoOptions = [
    { id: "", label: t("admin.activity-log.who.everyone") },
    { id: `person:${meId}`, label: t("admin.activity-log.who.you") },
    ...admins
      .filter((a) => a.id !== meId)
      .map((a) => ({ id: `person:${a.id}`, label: a.name })),
    ...AGENT_SLUGS.map((slug) => ({
      id: `agent:${slug}`,
      label: capital(slug),
    })),
    { id: "system", label: t("admin.activity-log.who.system") },
  ];
  const vm: ActivityLogVm = {
    filters: {
      who: { value: filters.who, options: whoOptions },
      what: {
        value: filters.what,
        options: [
          { id: "", label: t("admin.activity-log.what.all") },
          ...ACTIVITY_ACTIONS.map((action) => ({
            id: action,
            label: didText(action),
          })),
        ],
      },
      when: {
        value: filters.when,
        options: WHEN_CHOICES.map((id) => ({
          id,
          label: t(`admin.activity-log.range.${id}`),
        })),
      },
    },
    rows,
    range: {
      from: rows.length > 0 ? current.start + 1 : 0,
      to: current.start + rows.length,
    },
    hasPrevious: pages.length > 1,
    hasNext: shownPage?.next != null,
    loading: value.state === "loading",
  };

  const pick = (filter: ActivityFilterKind, choice: string) => {
    const next = { ...filters, [filter]: choice };
    setFilters(next);
    if (filter === "when") setFrom(fromOf(choice, now()));
    setPages([{ start: 0 }]);
  };

  return (
    <ActivityLogScreen
      vm={vm}
      onFilter={pick}
      onNext={() => {
        const next = loaded?.page.next;
        if (next)
          setPages([
            ...pages,
            { cursor: next, start: current.start + rows.length },
          ]);
      }}
      onPrevious={() => {
        if (pages.length > 1) setPages(pages.slice(0, -1));
      }}
    />
  );
}
