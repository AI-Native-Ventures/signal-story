import { useState, useRef, useCallback, useEffect } from "react";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { supportsNativeCapability } from "@/shared/api/nativeBridge";
import { isAutoUpdateSupported } from "@/shared/api/tauri";
import type { UpdateStatus } from "@/shared/api/updateTypes";

export type { UpdateStatus } from "@/shared/api/updateTypes";

const BACKGROUND_UPDATE_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;
const BACKGROUND_BLOCKED_STATES = new Set<UpdateStatus["state"]>([
  "checking",
  "available",
  "downloading",
  "installing",
  "ready",
  "manual-required",
]);

const DOWNLOAD_URL =
  "https://github.com/AI-Native-Ventures/signal-story/releases";

function toErrorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function isUpdaterUnavailable(message: string): boolean {
  return (
    message.includes("plugin updater not found") ||
    message.includes("not initialized")
  );
}

function canRunBackgroundCheck(status: UpdateStatus): boolean {
  return !BACKGROUND_BLOCKED_STATES.has(status.state);
}

function initialUpdateStatus(): UpdateStatus {
  return { state: "idle" };
}

export function useUpdater() {
  const [status, setStatusState] = useState<UpdateStatus>(initialUpdateStatus);
  const statusRef = useRef<UpdateStatus>(initialUpdateStatus());
  const updateRef = useRef<Update | null>(null);
  const checkInFlightRef = useRef(false);
  const downloadInFlightRef = useRef(false);
  const installInFlightRef = useRef(false);
  const manualResultRequestedRef = useRef(false);

  const setStatus = useCallback((nextStatus: UpdateStatus) => {
    statusRef.current = nextStatus;
    setStatusState(nextStatus);
  }, []);

  const closeUpdate = useCallback(async () => {
    if (downloadInFlightRef.current || installInFlightRef.current) {
      return;
    }
    const current = updateRef.current;
    if (current) {
      updateRef.current = null;
      await current.close();
    }
  }, []);

  const downloadUpdate = useCallback(async () => {
    if (downloadInFlightRef.current) {
      return;
    }

    downloadInFlightRef.current = true;
    try {
      const update = updateRef.current;
      if (!update) {
        return;
      }

      setStatus({ state: "downloading" });
      await update.download();
      setStatus({ state: "ready" });
    } catch (err) {
      setStatus({ state: "error", message: toErrorMessage(err) });
    } finally {
      downloadInFlightRef.current = false;
    }
  }, [setStatus]);

  const installAndRelaunch = useCallback(async () => {
    const electronUpdater = window.colonyDesktop?.updater;
    if (electronUpdater) {
      if (installInFlightRef.current) return;
      installInFlightRef.current = true;
      try {
        setStatus({ state: "installing" });
        const accepted = await electronUpdater.install();
        // A refused install has already pushed its own error (with the manual
        // download link); only an unexplained refusal falls back to this.
        if (!accepted && statusRef.current.state === "installing") {
          setStatus({ state: "unavailable" });
        }
      } catch (err) {
        setStatus({ state: "error", message: toErrorMessage(err) });
      } finally {
        installInFlightRef.current = false;
      }
      return;
    }
    if (!supportsNativeCapability("updater")) {
      setStatus({ state: "unavailable" });
      return;
    }
    if (installInFlightRef.current) {
      return;
    }

    const update = updateRef.current;
    if (!update) {
      return;
    }

    installInFlightRef.current = true;
    try {
      setStatus({ state: "installing" });
      await update.install();
      updateRef.current = null;
      await relaunch();
    } catch (err) {
      setStatus({ state: "error", message: toErrorMessage(err) });
    } finally {
      installInFlightRef.current = false;
    }
  }, [setStatus]);

  const runUpdateCheck = useCallback(
    async ({ background }: { background: boolean }) => {
      const electronUpdater = window.colonyDesktop?.updater;
      if (electronUpdater) {
        if (!background) setStatus({ state: "checking" });
        try {
          setStatus(await electronUpdater.check());
        } catch (err) {
          setStatus({ state: "error", message: toErrorMessage(err) });
        }
        return;
      }
      if (!supportsNativeCapability("updater")) {
        if (!background) {
          setStatus({ state: "unavailable" });
        }
        return;
      }
      if (checkInFlightRef.current) {
        if (!background) {
          manualResultRequestedRef.current = true;
          setStatus({ state: "checking" });
        }
        return;
      }

      if (background && !canRunBackgroundCheck(statusRef.current)) {
        return;
      }

      checkInFlightRef.current = true;
      manualResultRequestedRef.current = false;

      try {
        await closeUpdate();

        if (!background) {
          setStatus({ state: "checking" });
        }

        const update = await check({
          headers: { "Cache-Control": "no-cache" },
        });
        const shouldShowQuietResult =
          !background || manualResultRequestedRef.current;

        if (update) {
          // Check support BEFORE exposing any actionable state — on a Linux
          // .deb, the window between "available" and "manual-required" would
          // let a click reach an un-updatable install.
          const autoUpdateOk = await isAutoUpdateSupported();
          updateRef.current = update;
          if (autoUpdateOk) {
            setStatus({ state: "available", version: update.version });
            void downloadUpdate();
          } else {
            // .deb / non-AppImage: surface manual-download card instead.
            // updateRef is intentionally NOT retained — no install handle
            // should be kept when we will never install in-app.
            updateRef.current = null;
            setStatus({
              state: "manual-required",
              version: update.version,
              releaseUrl: DOWNLOAD_URL,
            });
          }
        } else if (shouldShowQuietResult) {
          setStatus({ state: "up-to-date" });
        }
      } catch (err) {
        const message = toErrorMessage(err);
        const shouldShowQuietResult =
          !background || manualResultRequestedRef.current;

        if (isUpdaterUnavailable(message)) {
          // Surface which branch fired on Windows builds where the updater
          // plugin is missing — distinguishes plugin-unavailable from a genuine
          // up-to-date result in Will's app log.
          console.warn(`updater unavailable: ${message}`);
          if (shouldShowQuietResult) {
            setStatus({ state: "unavailable" });
          }
          return;
        }

        if (shouldShowQuietResult) {
          setStatus({ state: "error", message });
        }
      } finally {
        manualResultRequestedRef.current = false;
        checkInFlightRef.current = false;
      }
    },
    [closeUpdate, downloadUpdate, setStatus],
  );

  const checkForUpdate = useCallback(async () => {
    await runUpdateCheck({ background: false });
  }, [runUpdateCheck]);

  const checkForUpdateInBackground = useCallback(async () => {
    await runUpdateCheck({ background: true });
  }, [runUpdateCheck]);

  useEffect(() => {
    const electronUpdater = window.colonyDesktop?.updater;
    if (electronUpdater) {
      let active = true;
      let pushedStatuses = 0;
      const unsubscribe = electronUpdater.subscribe((nextStatus) => {
        pushedStatuses += 1;
        if (active) setStatus(nextStatus);
      });
      const initialRevision = pushedStatuses;
      void electronUpdater
        .getStatus()
        .then((nextStatus) => {
          if (active && pushedStatuses === initialRevision)
            setStatus(nextStatus);
        })
        .catch((err) => {
          if (active)
            setStatus({ state: "error", message: toErrorMessage(err) });
        });
      return () => {
        active = false;
        unsubscribe();
      };
    }

    if (!supportsNativeCapability("updater")) {
      return;
    }

    void checkForUpdateInBackground();

    const intervalId = window.setInterval(() => {
      void checkForUpdateInBackground();
    }, BACKGROUND_UPDATE_CHECK_INTERVAL_MS);

    return () => {
      window.clearInterval(intervalId);
      closeUpdate();
    };
  }, [checkForUpdateInBackground, closeUpdate, setStatus]);

  return {
    status,
    checkForUpdate,
    installAndRelaunch,
  };
}
