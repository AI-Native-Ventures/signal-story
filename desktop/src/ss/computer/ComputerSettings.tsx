import { t } from "@signal-story/i18n";
import { Button, Notice } from "@signal-story/ui";
import { useCallback, useEffect, useRef, useState } from "react";
import type { ComputerPatch } from "../screens/Computer.vm.ts";
import { ComputerScreen } from "../screens/Computer.tsx";
import {
  type ComputerPreferences,
  DEFAULT_PREFERENCES,
  toComputerVm,
} from "./computerVm.ts";
import type { ComputerApi, ComputersResponse } from "./types.ts";

export const TAKEOVER_KEY = "computers.takeover_minutes";

export type ComputerSettingsProps = {
  api: ComputerApi;
  /** A newer app version on the canary channel (Task 20), when there is one. */
  updateTo?: string;
  needsCount?: number;
  /** "Link another": the app opens the first run for the next computer. */
  onLinkAnother?: () => void;
  /** This device has not been set up as a computer: the app shows the first run. */
  onNotSetUp?: () => void;
  /** "Update to x": the app takes the update from the canary channel (Task 20). */
  onUpdate?: () => void;
};

type Loaded = { response: ComputersResponse; takeoverMinutes: number };

/**
 * Settings, This computer: loads the computers and the takeover setting, and saves the takeover minutes (the only one of
 * the screen's settings that is stored in Phase 1; the other four are kept for the session). A reload after each save
 * shows what the relay now has.
 */
export function ComputerSettings({
  api,
  updateTo,
  needsCount,
  onLinkAnother,
  onNotSetUp,
  onUpdate,
}: ComputerSettingsProps) {
  const [loaded, setLoaded] = useState<Loaded | undefined>();
  const [failed, setFailed] = useState(false);
  const [preferences, setPreferences] =
    useState<ComputerPreferences>(DEFAULT_PREFERENCES);
  const notSetUp = useRef(onNotSetUp);
  notSetUp.current = onNotSetUp;

  const load = useCallback(async () => {
    try {
      const [response, takeoverMinutes] = await Promise.all([
        api.list(),
        api.getSetting(TAKEOVER_KEY),
      ]);
      setLoaded({ response, takeoverMinutes });
      setFailed(false);
      if (!response.computers.some((c) => c.thisComputer)) notSetUp.current?.();
    } catch {
      setFailed(true);
    }
  }, [api]);

  useEffect(() => {
    void load();
  }, [load]);

  if (failed && !loaded)
    return (
      <Notice surface="admin" tone="danger" layout="row">
        <span>{t("computer.loadError")}</span>
        <Button size="admin-34" variant="secondary" onClick={() => void load()}>
          {t("firstRun.checkAgain")}
        </Button>
      </Notice>
    );
  if (!loaded) return <p role="status">{t("computer.loading")}</p>;
  const vm = toComputerVm({
    ...loaded,
    preferences,
    updateTo,
    needsCount,
  });
  if (!vm) return null;

  const onSave = async (patch: ComputerPatch) => {
    if (patch.takeoverMinutes !== undefined) {
      await api.saveSetting(TAKEOVER_KEY, patch.takeoverMinutes);
    }
    setPreferences((p) => ({
      keepAwake: patch.keepAwake ?? p.keepAwake,
      openAtStart: patch.openAtStart ?? p.openAtStart,
      pluggedInOnly: patch.pluggedInOnly ?? p.pluggedInOnly,
      offHours: patch.offHours ?? p.offHours,
    }));
    await load();
  };

  return (
    <ComputerScreen
      vm={vm}
      onSave={onSave}
      onLinkAnother={onLinkAnother}
      onUpdate={onUpdate}
    />
  );
}
