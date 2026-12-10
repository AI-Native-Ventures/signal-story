import * as React from "react";
import { useQueryClient } from "@tanstack/react-query";

import { useMyRelayMembershipLookupQuery } from "@/features/community-members/hooks";
import { SettingsOptionGroup } from "@/features/settings/ui/SettingsOptionGroup";
import { useIdentityQuery } from "@/shared/api/hooks";
import { Button } from "@/shared/ui/button";
import { cn } from "@/shared/lib/cn";
import {
  connectWhatsApp,
  disconnectWhatsApp,
  loadWhatsAppTemplates,
  whatsappCommandKinds,
} from "./whatsappOutreachApi";
import {
  getWhatsAppDailyCapProgress,
  type WhatsAppTemplate,
} from "./whatsappOutreachModels";
import { WhatsAppNumbersSection } from "./WhatsAppNumbersSection";
import {
  whatsappCapTotal,
  whatsappCompanyNoticesApply,
  whatsappHasPerNumberCaps,
} from "./whatsappNumbers";
import { WhatsAppTemplatesSection } from "./WhatsAppTemplatesSection";
import { WhatsAppPendingBatches } from "./WhatsAppPendingBatches";
import { WhatsAppSafetySettings } from "./WhatsAppSafetySettings";
import {
  useInvalidateWhatsAppQueries,
  useWhatsAppCommand,
  useWhatsAppRelayUrl,
  useWhatsAppSafetyLedgerQuery,
  useWhatsAppStatusQuery,
  useWhatsAppTemplatesQuery,
  whatsappOutreachQueryKeys,
} from "./whatsappOutreachQueries";
import { WhatsAppSettingsRateLimitState } from "./WhatsAppSettingsRateLimitState";
import { isRelayHttpRateLimitError } from "@/shared/api/relayHttpRequestGate";
import {
  aiPlanReserveChipLabel,
  useAiPlanReserveOverride,
  useAiPlanReserveQuery,
  useAiPlanReserveUpdate,
} from "./aiPlanUsage";
import "./whatsappOutreach.css";

function ownerPauseDetail({
  pausedAt,
  pausedBy,
  currentPubkey,
}: {
  pausedAt: string | null;
  pausedBy: string | null;
  currentPubkey: string | undefined;
}) {
  const owner =
    pausedBy && currentPubkey && pausedBy === currentPubkey
      ? "you"
      : pausedBy
        ? `owner ${pausedBy.slice(0, 8)}`
        : "an owner";
  const timestamp = pausedAt ? Date.parse(pausedAt) : Number.NaN;
  if (!Number.isFinite(timestamp)) return `Paused by ${owner}.`;
  const when = new Intl.DateTimeFormat("en-ZA", {
    dateStyle: "medium",
    timeStyle: "short",
    timeZone: "Africa/Johannesburg",
  }).format(new Date(timestamp));
  return `Paused by ${owner} at ${when}.`;
}

export function WhatsAppSettingsPanel() {
  const relayUrl = useWhatsAppRelayUrl();
  const membership = useMyRelayMembershipLookupQuery();
  const identity = useIdentityQuery();
  const currentPubkey = identity.data?.pubkey;
  const role = membership.data?.membership?.role;
  const canManage =
    membership.data?.membershipRequired === false ||
    role === "owner" ||
    role === "admin";
  const canManagePlan =
    membership.data?.membershipRequired === false || role === "owner";
  const statusQuery = useWhatsAppStatusQuery();
  const aiPlanReserveQuery = useAiPlanReserveQuery();
  const aiPlanReserve = aiPlanReserveQuery.data;
  const reserveReadFailed = aiPlanReserveQuery.isError;
  const reservePercent = aiPlanReserve?.preference.reservedPercent;
  const updateAiPlanReserve = useAiPlanReserveUpdate();
  const overrideAiPlanReserve = useAiPlanReserveOverride();
  const safetyLedgerQuery = useWhatsAppSafetyLedgerQuery(
    canManage && statusQuery.data?.connected === true,
  );
  const templatesQuery = useWhatsAppTemplatesQuery(
    statusQuery.data?.connected === true,
  );
  const queryClient = useQueryClient();
  const invalidate = useInvalidateWhatsAppQueries();
  const command = useWhatsAppCommand();
  const [busy, setBusy] = React.useState(false);
  // "Syncing" is only the owner's own sync, never a background refresh of the list.
  const [syncingTemplates, setSyncingTemplates] = React.useState(false);
  const [error, setError] = React.useState("");
  const [success, setSuccess] = React.useState("");
  const [capDraft, setCapDraft] = React.useState<string | null>(null);
  const [reserveDraft, setReserveDraft] = React.useState<string | null>(null);
  const [reserveBusy, setReserveBusy] = React.useState(false);
  const [reserveError, setReserveError] = React.useState("");
  const [confirmDisconnect, setConfirmDisconnect] = React.useState(false);
  const [activeSection, setActiveSection] = React.useState("wa-number");

  const status = statusQuery.data;
  const templates = templatesQuery.data ?? status?.templates ?? [];
  // With a cap per number the company line is the total of every number's cap and the single
  // company cap field goes away. An older relay keeps the one company cap.
  const perNumberCaps = status
    ? whatsappHasPerNumberCaps(status.numbers, status.numbersReported)
    : false;
  const capTotal = status
    ? perNumberCaps
      ? whatsappCapTotal(status.numbers)
      : status.dailyNewChatCap
    : 0;
  // The 1,000 limit is one number's cap; the total of several may be higher.
  const progress = status
    ? perNumberCaps
      ? {
          sent: status.newChatsSentToday,
          cap: capTotal,
          percentage:
            capTotal === 0
              ? 0
              : Math.min(
                  100,
                  Math.round((status.newChatsSentToday / capTotal) * 100),
                ),
        }
      : getWhatsAppDailyCapProgress(status.newChatsSentToday, capTotal)
    : null;

  React.useEffect(() => {
    setCapDraft(status ? String(status.dailyNewChatCap) : null);
  }, [status?.dailyNewChatCap, status]);

  React.useEffect(() => {
    if (reservePercent !== undefined) {
      setReserveDraft(String(reservePercent));
    }
  }, [reservePercent]);

  async function submitConnect(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!relayUrl || !canManage || busy) return;
    setError("");
    setSuccess("");
    const form = event.currentTarget;
    const formData = new FormData(form);
    const credentials = {
      accessToken: String(formData.get("accessToken") ?? ""),
      phoneNumberId: String(formData.get("phoneNumberId") ?? "").trim(),
      wabaId: String(formData.get("wabaId") ?? "").trim(),
      appSecret: String(formData.get("appSecret") ?? ""),
    };
    form.reset();
    if (Object.values(credentials).some((value) => !value)) {
      setError("Enter all four details from Meta for Developers.");
      return;
    }
    setBusy(true);
    try {
      const connected = await connectWhatsApp(relayUrl, credentials);
      queryClient.setQueryData(
        whatsappOutreachQueryKeys.status(relayUrl),
        connected,
      );
      await invalidate();
      setSuccess("Your WhatsApp number is connected.");
    } catch (connectError) {
      setError(
        connectError instanceof Error
          ? connectError.message
          : "Could not connect this number.",
      );
    } finally {
      setBusy(false);
    }
  }

  async function saveCap(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canManage || !status || !capDraft || busy) return;
    const cap = Number(capDraft);
    if (!Number.isInteger(cap) || cap < 0 || cap > 1000) {
      setError("Choose a daily cap from 0 to 1,000.");
      return;
    }
    setError("");
    setSuccess("");
    setBusy(true);
    try {
      await command(whatsappCommandKinds.settings, {
        v: 1,
        dailyNewChatCap: cap,
      });
      setSuccess("Daily cap saved.");
    } catch (saveError) {
      setError(
        saveError instanceof Error
          ? saveError.message
          : "Could not save the cap.",
      );
    } finally {
      setBusy(false);
    }
  }

  async function setPaused(paused: boolean) {
    if (!canManage || !status || busy) return;
    setBusy(true);
    setError("");
    setSuccess("");
    try {
      await command(whatsappCommandKinds.settings, {
        v: 1,
        sendingPaused: paused,
      });
      setSuccess(
        paused
          ? "All WhatsApp sending is paused."
          : "WhatsApp sending resumed.",
      );
    } catch (pauseError) {
      const detail =
        pauseError instanceof Error
          ? pauseError.message
          : "The relay rejected the requested change.";
      setError(
        `The relay did not ${paused ? "pause all WhatsApp sending" : "resume WhatsApp sending"}. ${detail}`,
      );
    } finally {
      setBusy(false);
    }
  }

  async function saveAiPlanReserve(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!aiPlanReserve || !canManagePlan || reserveBusy) return;
    const reservedPercent = Number(reserveDraft);
    if (
      !Number.isInteger(reservedPercent) ||
      reservedPercent < 0 ||
      reservedPercent > 100
    ) {
      setReserveError("Choose a whole percentage from 0 to 100.");
      return;
    }
    setReserveBusy(true);
    setReserveError("");
    try {
      const next = await updateAiPlanReserve({
        ...aiPlanReserve.preference,
        reservedPercent,
      });
      setReserveDraft(String(next.preference.reservedPercent));
    } catch (reserveSaveError) {
      setReserveError(
        reserveSaveError instanceof Error
          ? reserveSaveError.message
          : "Could not save the AI plan reserve.",
      );
    } finally {
      setReserveBusy(false);
    }
  }

  async function setAiPlanReserveEnabled(enabled: boolean) {
    if (!aiPlanReserve || !canManagePlan || reserveBusy) return;
    setReserveBusy(true);
    setReserveError("");
    try {
      await updateAiPlanReserve({
        ...aiPlanReserve.preference,
        enabled,
      });
    } catch (reserveUpdateError) {
      setReserveError(
        reserveUpdateError instanceof Error
          ? reserveUpdateError.message
          : "Could not update the AI plan reserve.",
      );
    } finally {
      setReserveBusy(false);
    }
  }

  async function allowAiPlanReserveOnce() {
    if (!canManagePlan || reserveBusy) return;
    setReserveBusy(true);
    setReserveError("");
    try {
      await overrideAiPlanReserve();
    } catch (reserveOverrideError) {
      setReserveError(
        reserveOverrideError instanceof Error
          ? reserveOverrideError.message
          : "Could not allow Scout once.",
      );
    } finally {
      setReserveBusy(false);
    }
  }

  async function syncTemplates() {
    if (!relayUrl || !canManage || busy) return;
    setError("");
    setSuccess("");
    setBusy(true);
    setSyncingTemplates(true);
    try {
      const synced = await loadWhatsAppTemplates(relayUrl, true);
      queryClient.setQueryData(
        whatsappOutreachQueryKeys.templates(relayUrl),
        synced,
      );
      await invalidate();
      setSuccess("Templates synced from Meta.");
    } catch (syncError) {
      setError(
        syncError instanceof Error
          ? syncError.message
          : "Could not sync templates.",
      );
    } finally {
      setBusy(false);
      setSyncingTemplates(false);
    }
  }

  async function renameTemplate(template: WhatsAppTemplate, title: string) {
    if (!canManage) return;
    setError("");
    setSuccess("");
    await command(whatsappCommandKinds.settings, {
      v: 1,
      templateTitle: {
        template: template.name,
        language: template.language,
        title,
        propose: false,
      },
    });
    setSuccess("Signal Story display title saved.");
  }

  async function disconnect() {
    if (!relayUrl || !canManage || busy) return;
    if (!confirmDisconnect) {
      setConfirmDisconnect(true);
      return;
    }
    setBusy(true);
    setError("");
    setSuccess("");
    try {
      const disconnected = await disconnectWhatsApp(relayUrl);
      queryClient.setQueryData(
        whatsappOutreachQueryKeys.status(relayUrl),
        disconnected,
      );
      setConfirmDisconnect(false);
      await invalidate();
      setSuccess(
        "WhatsApp is disconnected. Your chat history remains in Signal Story.",
      );
    } catch (disconnectError) {
      setError(
        disconnectError instanceof Error
          ? disconnectError.message
          : "Could not disconnect WhatsApp.",
      );
    } finally {
      setBusy(false);
    }
  }

  if (statusQuery.isPending) {
    return (
      <div aria-busy="true" className="c3wa-loading">
        Loading WhatsApp settings…
      </div>
    );
  }

  if (statusQuery.isError) {
    if (isRelayHttpRateLimitError(statusQuery.error)) {
      return <WhatsAppSettingsRateLimitState />;
    }
    return (
      <section
        className="c3wa-root c3wa-settings"
        data-testid="whatsapp-settings"
      >
        <div className="c3wa-alert" role="alert">
          {statusQuery.error instanceof Error
            ? statusQuery.error.message
            : "WhatsApp settings could not be loaded."}
        </div>
        <Button
          onClick={() => void statusQuery.refetch()}
          type="button"
          variant="outline"
        >
          Try again
        </Button>
      </section>
    );
  }

  if (!status) return null;

  return (
    <section
      className="c3wa-root c3wa-settings"
      data-testid="whatsapp-settings"
    >
      {!canManage ? (
        <p className="c3wa-readonly-note">
          Only a workspace owner or admin can change WhatsApp settings.
        </p>
      ) : null}
      {error ? (
        <div className="c3wa-alert" role="alert">
          {error}
        </div>
      ) : null}
      {success ? (
        <div className="c3wa-success" role="status">
          {success}
        </div>
      ) : null}

      <WhatsAppPendingBatches canManage={canManage} templates={templates} />

      {!status.connected ? (
        <>
          <SettingsOptionGroup className="c3wa-group">
            <div className="c3wa-connect-intro">
              <header>
                <h2>Connect your business number</h2>
                <span>Not connected</span>
              </header>
              <p>
                Signal Story uses the official WhatsApp Cloud API from Meta.
                Scout prepares each batch and you approve it before anything is
                sent. Replies come back to a private #Outreach channel.
              </p>
              <div className="c3wa-prerequisites">
                <p>
                  <span>1</span>A verified business number in Meta Business
                  Manager.
                </p>
                <p>
                  <span>2</span>An app in Meta for Developers with WhatsApp
                  added.
                </p>
                <p>
                  <span>3</span>Your four details below, copied from that app.
                </p>
              </div>
            </div>
          </SettingsOptionGroup>

          <SettingsOptionGroup className="c3wa-group">
            <form
              aria-labelledby="wa-connect-title"
              className="c3wa-connect-form"
              data-testid="whatsapp-connect-form"
              onSubmit={(event) => void submitConnect(event)}
            >
              <h2 id="wa-connect-title">Details from Meta for Developers</h2>
              <p className="c3wa-connect-description">
                The access token and app secret are write-only. Signal Story
                clears them from the form as soon as you connect.
              </p>
              <div className="c3wa-form-grid">
                <div className="cs-field">
                  <label className="cs-label" htmlFor="wa-access-token">
                    Access token
                  </label>
                  <input
                    autoComplete="off"
                    className="cs-input"
                    data-testid="wa-access-token"
                    id="wa-access-token"
                    name="accessToken"
                    placeholder="Paste the token"
                    required
                    type="password"
                  />
                  <span className="cs-help">
                    Your app › WhatsApp › API Setup. Use a permanent system user
                    token.
                  </span>
                </div>
                <div className="cs-field">
                  <label className="cs-label" htmlFor="wa-phone-number-id">
                    Phone number ID
                  </label>
                  <input
                    autoComplete="off"
                    className="cs-input"
                    data-testid="wa-phone-number-id"
                    id="wa-phone-number-id"
                    inputMode="numeric"
                    name="phoneNumberId"
                    pattern="[0-9]+"
                    placeholder="Numbers only"
                    required
                  />
                  <span className="cs-help">
                    WhatsApp › API Setup, under your business number.
                  </span>
                </div>
                <div className="cs-field">
                  <label className="cs-label" htmlFor="wa-waba-id">
                    WhatsApp business account ID
                  </label>
                  <input
                    autoComplete="off"
                    className="cs-input"
                    data-testid="wa-waba-id"
                    id="wa-waba-id"
                    inputMode="numeric"
                    name="wabaId"
                    pattern="[0-9]+"
                    placeholder="Numbers only"
                    required
                  />
                  <span className="cs-help">
                    WhatsApp › API Setup, next to the phone number ID.
                  </span>
                </div>
                <div className="cs-field">
                  <label className="cs-label" htmlFor="wa-app-secret">
                    App secret
                  </label>
                  <input
                    autoComplete="off"
                    className="cs-input"
                    data-testid="wa-app-secret"
                    id="wa-app-secret"
                    name="appSecret"
                    placeholder="Paste the secret"
                    required
                    type="password"
                  />
                  <span className="cs-help">
                    App settings › Basic › App secret. Proves replies really
                    come from Meta.
                  </span>
                </div>
              </div>
              <div className="c3wa-privacy-note">
                <span aria-hidden="true">⌑</span>The token and secret are stored
                encrypted and never shown again after you save.
              </div>
              <div className="c3wa-connect-actions">
                <Button
                  disabled={!canManage || busy}
                  data-testid="whatsapp-connect-submit"
                  type="submit"
                >
                  {busy ? "Connecting…" : "Connect"}
                </Button>
                <p>
                  Next, Signal Story shows the callback URL and verify token to
                  paste into WhatsApp › Configuration.
                </p>
              </div>
            </form>
          </SettingsOptionGroup>
        </>
      ) : (
        <>
          <nav aria-label="WhatsApp sections" className="c3wa-subnav">
            {[
              {
                id: "wa-number",
                label: status.numbers.length > 1 ? "Numbers" : "Number",
                count: status.numbers.length > 1 ? status.numbers.length : null,
              },
              { id: "wa-sending", label: "Sending", count: null },
              { id: "wa-safety", label: "Safety", count: null },
              { id: "wa-templates", label: "Templates", count: null },
            ].map((item) => (
              <button
                aria-current={activeSection === item.id ? "page" : undefined}
                key={item.id}
                onClick={() => {
                  setActiveSection(item.id);
                  const section = document.getElementById(item.id);
                  if (!section) return;
                  const behavior = window.matchMedia(
                    "(prefers-reduced-motion: reduce)",
                  ).matches
                    ? "instant"
                    : "smooth";
                  section.scrollIntoView({ behavior, block: "start" });
                }}
                type="button"
              >
                {item.label}
                {item.count !== null ? (
                  <span className="c3wa-subnav-count">{item.count}</span>
                ) : null}
              </button>
            ))}
          </nav>

          <WhatsAppNumbersSection
            canManage={canManage}
            onError={(message) => {
              setError(message);
              if (message) setSuccess("");
            }}
            onSuccess={(message) => {
              setSuccess(message);
              if (message) setError("");
            }}
            status={status}
          />

          <SettingsOptionGroup className="c3wa-group">
            <div className="c3wa-sending" id="wa-sending">
              <header className="c3wa-section-head">
                <h2>Sending</h2>
                <span
                  className={cn(
                    "c3wa-chip",
                    status.sendingPaused ? "is-yellow" : "is-green",
                  )}
                >
                  {status.sendingPaused ? "Sending is paused" : "Sending is on"}
                </span>
              </header>
              <div className="c3wa-pause-row">
                <div>
                  <strong>
                    {status.ownerPaused
                      ? "Resume all sending"
                      : "Pause all sending"}
                  </strong>
                  <span>
                    {status.ownerPaused
                      ? "Your owner pause is active. Resume only clears your pause."
                      : "Stops new chats and agent replies at once. Nothing waiting is lost."}
                  </span>
                </div>
                <button
                  aria-checked={status.ownerPaused}
                  aria-label={
                    status.ownerPaused
                      ? "Resume all WhatsApp sending"
                      : "Pause all WhatsApp sending"
                  }
                  className="c3wa-switch"
                  data-testid="whatsapp-pause-switch"
                  disabled={!canManage || busy}
                  onClick={() => void setPaused(!status.ownerPaused)}
                  role="switch"
                  type="button"
                >
                  <span aria-hidden="true" />
                </button>
              </div>
              {status.ownerPaused ? (
                <p
                  className="c3wa-pause-reason"
                  data-testid="whatsapp-owner-pause-detail"
                >
                  {ownerPauseDetail({
                    pausedAt: status.ownerPausedAt,
                    pausedBy: status.ownerPausedBy,
                    currentPubkey,
                  })}
                </p>
              ) : status.pauseReason && whatsappCompanyNoticesApply(status) ? (
                <p className="c3wa-pause-reason">{status.pauseReason}</p>
              ) : null}
              <div className="c3wa-send-approval">
                <span aria-hidden="true">✓</span>
                <div>
                  <strong>
                    Agents’ replies and follow-ups wait for your OK
                  </strong>
                  <span>
                    A batch approval covers only the first message to each lead.
                    Messages you type yourself send at once.
                  </span>
                </div>
                <span className="c3wa-always-on">✓ Always on</span>
              </div>
              <div className="c3wa-cap-progress">
                <div>
                  <strong>New chats today</strong>
                  <span>
                    <b>{progress?.sent ?? 0}</b> of{" "}
                    {progress?.cap ?? status.dailyNewChatCap}
                  </span>
                </div>
                <div
                  className="c3wa-progress-track"
                  role="progressbar"
                  aria-label="New chats today"
                  aria-valuemax={progress?.cap ?? 0}
                  aria-valuemin={0}
                  aria-valuenow={Math.min(
                    progress?.sent ?? 0,
                    progress?.cap ?? 0,
                  )}
                >
                  <span style={{ width: `${progress?.percentage ?? 0}%` }} />
                </div>
                <p id="wa-cap-progress">
                  {perNumberCaps
                    ? "The total of every number's cap. Set each cap from its number's menu. Replies are never capped."
                    : "Replies are never capped. New chats over the cap wait for tomorrow."}
                </p>
              </div>
              {perNumberCaps ? null : (
                <form
                  className="c3wa-cap-form"
                  onSubmit={(event) => void saveCap(event)}
                >
                  <div className="c3wa-cap-copy">
                    <label htmlFor="wa-daily-cap">Daily cap on new chats</label>
                    <span>Starts at 30. Change it any time.</span>
                  </div>
                  <div className="c3wa-cap-control">
                    <input
                      aria-describedby="wa-cap-progress"
                      data-testid="whatsapp-daily-cap"
                      id="wa-daily-cap"
                      inputMode="numeric"
                      max={1000}
                      min={0}
                      onChange={(event) =>
                        setCapDraft(event.currentTarget.value)
                      }
                      type="number"
                      value={capDraft ?? status.dailyNewChatCap}
                    />
                    <Button
                      disabled={!canManage || busy}
                      size="sm"
                      type="submit"
                      variant="outline"
                    >
                      Save cap
                    </Button>
                  </div>
                </form>
              )}
              <div
                className="c3wa-plan-reserve"
                data-testid="ai-plan-reserve-setting"
              >
                <form
                  className="c3wa-plan-reserve-form"
                  onSubmit={(event) => void saveAiPlanReserve(event)}
                >
                  <div className="c3wa-plan-reserve-copy">
                    <strong>Keep my AI plan free</strong>
                    <span>
                      {reserveReadFailed
                        ? "AI plan usage could not be checked. Try again."
                        : aiPlanReserve?.admission.reasonCode ===
                            "usage_unavailable"
                          ? "usage not available for your AI. This reserve does not apply."
                          : aiPlanReserve?.admission.state === "paused"
                            ? aiPlanReserve.admission.reason
                            : "Scout pauses new outreach drafting before it uses your reserved share. Existing drafts stay untouched and nothing sends automatically."}
                    </span>
                  </div>
                  <div className="c3wa-plan-reserve-controls">
                    <button
                      aria-checked={aiPlanReserve?.preference.enabled ?? false}
                      aria-label={
                        aiPlanReserve?.preference.enabled
                          ? "Turn off AI plan reserve"
                          : "Turn on AI plan reserve"
                      }
                      className="c3wa-switch"
                      data-testid="ai-plan-reserve-switch"
                      disabled={!aiPlanReserve || !canManagePlan || reserveBusy}
                      onClick={() =>
                        void setAiPlanReserveEnabled(
                          !aiPlanReserve?.preference.enabled,
                        )
                      }
                      role="switch"
                      type="button"
                    >
                      <span aria-hidden="true" />
                    </button>
                    <label htmlFor="wa-ai-plan-reserve">Keep free</label>
                    <input
                      aria-describedby="wa-ai-plan-reserve-status"
                      className="c3wa-plan-reserve-input"
                      disabled={!aiPlanReserve || !canManagePlan || reserveBusy}
                      id="wa-ai-plan-reserve"
                      inputMode="numeric"
                      max={100}
                      min={0}
                      onChange={(event) =>
                        setReserveDraft(event.currentTarget.value)
                      }
                      type="number"
                      value={
                        reserveDraft ??
                        aiPlanReserve?.preference.reservedPercent ??
                        25
                      }
                    />
                    <span aria-hidden="true">%</span>
                    <Button
                      disabled={!aiPlanReserve || !canManagePlan || reserveBusy}
                      size="sm"
                      type="submit"
                      variant="outline"
                    >
                      Save reserve
                    </Button>
                  </div>
                </form>
                <p aria-live="polite" id="wa-ai-plan-reserve-status">
                  {aiPlanReserveQuery.isPending
                    ? "Checking usage"
                    : reserveReadFailed
                      ? "AI plan usage could not be checked."
                      : aiPlanReserve
                        ? aiPlanReserveChipLabel(aiPlanReserve)
                        : "usage not available for your AI"}
                </p>
                {reserveError ? <p role="alert">{reserveError}</p> : null}
                {aiPlanReserve?.admission.state === "paused" &&
                canManagePlan ? (
                  <Button
                    className="c3wa-plan-reserve-override"
                    disabled={reserveBusy}
                    onClick={() => void allowAiPlanReserveOnce()}
                    size="sm"
                    type="button"
                    variant="outline"
                  >
                    Allow Scout once
                  </Button>
                ) : null}
              </div>
            </div>
          </SettingsOptionGroup>

          <SettingsOptionGroup className="c3wa-group">
            <WhatsAppSafetySettings
              canManage={canManage}
              ledger={safetyLedgerQuery.data}
              loading={safetyLedgerQuery.isPending}
              unavailable={safetyLedgerQuery.isError}
            />
          </SettingsOptionGroup>

          <WhatsAppTemplatesSection
            busy={busy}
            canManage={canManage}
            mergedTemplates={templates}
            numbers={status.numbers}
            numbersReported={status.numbersReported}
            onRename={renameTemplate}
            onSync={() => void syncTemplates()}
            syncing={syncingTemplates}
          />

          <div className="c3wa-disconnect-row">
            <div>
              <strong>Disconnect WhatsApp</strong>
              <span>
                Agents stop sending at once. Chats and leads stay in Signal
                Story.
              </span>
            </div>
            {confirmDisconnect ? (
              <span>
                Disconnect this number? Chat history stays in Signal Story.
              </span>
            ) : null}
            {confirmDisconnect ? (
              <Button
                disabled={busy}
                onClick={() => setConfirmDisconnect(false)}
                type="button"
                variant="outline"
              >
                Cancel
              </Button>
            ) : null}
            <Button
              className="c3wa-disconnect"
              disabled={!canManage || busy}
              data-testid="whatsapp-disconnect"
              onClick={() => void disconnect()}
              type="button"
              variant="outline"
            >
              {confirmDisconnect ? "Confirm disconnect" : "Disconnect"}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}
