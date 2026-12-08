import * as React from "react";

import { useManagedAgentsQuery } from "@/features/agents/hooks";
import { useCommunities } from "@/features/communities/useCommunities";
import { sanitizeUntrusted } from "../../../../electron/browser-broker/redaction.mjs";
import { browserCommunityOrigin } from "../../../../electron/browser-broker/session-context.mjs";
import { useWorkAreaChannel } from "../dock/workAreaChannelContext";
import { createBrowserControlStore } from "./browserControlStore";
import { getBrowserBusinessId } from "./browserTabsStore";
import { browserHost } from "@/shared/api/browserHost";
import {
  browserApprovalOrigin,
  browserConfirmationTitle,
  browserTaskScope,
} from "./browserTaskScope";

/** What the page's footer says about who can use this tab. */
export type BrowserSharing = {
  /** AI employees of the business share its tabs (no approval needed). */
  defaultAccess: boolean;
  /** An AI employee has control of this tab right now. */
  agentHasIt: boolean;
};

/** Person-owned approval and recovery controls above the native browser view. */
export function BrowserAgentControls({
  channelId,
  hostId,
  active,
  url,
  isPrivate = false,
  onSharingChange,
}: {
  channelId: string;
  hostId: string | null;
  active: boolean;
  url: string;
  /** The person keeps this tab to themselves: AI employees cannot see it. */
  isPrivate?: boolean;
  onSharingChange?: (sharing: BrowserSharing) => void;
}) {
  const channel = useWorkAreaChannel();
  const { activeCommunity } = useCommunities();
  let communityOrigin: string | null = null;
  try {
    communityOrigin = browserCommunityOrigin(activeCommunity?.relayUrl ?? "");
  } catch {
    // A missing community cannot authorize a browser task.
  }
  const businessId = getBrowserBusinessId();
  const taskId = browserTaskScope(
    channelId,
    channel?.channelType ?? "",
    channel?.threadRootId,
  );
  const store = React.useMemo(
    () =>
      createBrowserControlStore({
        businessId: businessId ?? "",
        tabId: hostId ?? "",
        taskId,
        communityOrigin,
      }),
    [businessId, hostId, taskId, communityOrigin],
  );
  const state = React.useSyncExternalStore(
    store.subscribe,
    store.getSnapshot,
    store.getSnapshot,
  );
  const agents = useManagedAgentsQuery({ enabled: state.enabled });
  const [selectedAgent, setSelectedAgent] = React.useState("");
  const [approving, setApproving] = React.useState(false);
  const [uploadReady, setUploadReady] = React.useState<string | null>(null);
  const agentSelectId = React.useId();
  const site = browserApprovalOrigin(url);
  const grant = state.grant;
  const name = sanitizeUntrusted(
    agents.data?.find((agent) => agent.pubkey === grant?.agentId)?.name ??
      "Agent",
    80,
  );
  // The agent's own session decides its task: threads for a thread policy,
  // otherwise the channel (or DM) conversation.
  const threadTask = taskId?.startsWith("thread:") === true;
  const eligible = (agents.data ?? []).filter(
    (agent) =>
      agent.status === "running" &&
      agent.relayUrl === activeCommunity?.relayUrl &&
      (threadTask
        ? agent.sessionPolicy === "thread"
        : channel?.channelType === "dm" || agent.sessionPolicy !== "thread"),
  );
  const taskLabel = threadTask
    ? "this thread"
    : channel?.channelType === "dm"
      ? "this conversation"
      : "this channel";
  const busy = state.busy !== null;
  // Default access: AI employees of the business share its tabs, so there is
  // nothing to allow. The person keeps a tab private, or takes it back.
  const shared = state.defaultAccess;

  React.useEffect(() => {
    setApproving(false);
    setUploadReady(null);
    void store.start();
    return () => store.dispose();
  }, [store]);

  React.useEffect(() => {
    if (!hostId) return;
    let current = true;
    let retryTimer: number | undefined;
    let attempt = 0;
    const labels = (agents.data ?? []).map((agent) => ({
      agentId: agent.pubkey.toLowerCase(),
      name: agent.name,
    }));
    const syncLabels = () => {
      void browserHost.setAgentCursorLabels(hostId, labels).catch((error) => {
        if (!current) return;
        if (attempt < 2) {
          attempt += 1;
          retryTimer = window.setTimeout(syncLabels, attempt * 250);
          return;
        }
        window.reportError(error);
      });
    };
    syncLabels();
    return () => {
      current = false;
      if (retryTimer !== undefined) window.clearTimeout(retryTimer);
    };
  }, [agents.data, hostId]);
  const defaultAccess = state.defaultAccess;
  const agentHasIt = Boolean(grant);
  React.useEffect(() => {
    onSharingChange?.({ defaultAccess, agentHasIt });
    return () => onSharingChange?.({ defaultAccess: false, agentHasIt: false });
  }, [defaultAccess, agentHasIt, onSharingChange]);

  React.useEffect(() => {
    if (grant) setApproving(false);
  }, [grant]);

  // Store operations expose their failure through the visible retry affordance.
  const run = (action: () => Promise<unknown>) => {
    void action().catch(() => {});
  };

  if (!state.enabled && !state.error) return null;

  return (
    <section
      aria-label="Agent browser controls"
      className="flex max-h-80 shrink-0 flex-col gap-2 overflow-y-auto border-b border-border px-3 py-2 text-xs"
      data-testid="browser-agent-controls"
    >
      <div className="sticky top-0 z-10 flex flex-wrap items-center justify-between gap-2 bg-background">
        <span aria-live="polite" role="status" data-testid="browser-controller">
          {grant
            ? `${name} has control`
            : state.recoveryRequired
              ? "Agent access revoked; control recovery needed"
              : shared
                ? isPrivate
                  ? "Private: AI employees cannot see this tab"
                  : "AI employees can use this tab"
                : "You’re browsing"}
        </span>
        {grant ? (
          <div className="flex gap-2">
            <button
              className="colony-work-area-choice"
              disabled={state.busy === "stop" || state.busy === "take-over"}
              onClick={() => run(store.stop)}
              type="button"
            >
              Stop
            </button>
            <button
              className="colony-work-area-choice"
              disabled={state.busy === "stop" || state.busy === "take-over"}
              onClick={() => run(store.takeOver)}
              type="button"
            >
              Take over
            </button>
          </div>
        ) : shared ? null : (
          <button
            className="colony-work-area-choice"
            disabled={
              !state.enabled ||
              !hostId ||
              !site ||
              !taskId ||
              busy ||
              state.recoveryRequired
            }
            onClick={() => setApproving(true)}
            type="button"
          >
            Allow an agent
          </button>
        )}
      </div>
      {state.sendOrigins.length ? (
        <div className="flex flex-col gap-1" data-testid="browser-send-rules">
          {state.sendOrigins.map((origin) => {
            const host = new URL(origin).host;
            return (
              <div
                className="flex min-w-0 items-center justify-between gap-2"
                key={origin}
              >
                <span className="min-w-0 truncate">
                  Agents send without asking on <strong>{host}</strong>
                </span>
                <button
                  aria-label={`Ask again before sending on ${host}`}
                  className="colony-work-area-choice shrink-0"
                  disabled={busy}
                  onClick={() => run(() => store.removeSendOrigin(origin))}
                  type="button"
                >
                  Ask again
                </button>
              </div>
            );
          })}
        </div>
      ) : null}
      {state.recoveryRequired ? (
        <div role="alert">
          <p>Agent access is revoked. Native browser controls need recovery.</p>
          <button
            type="button"
            className="colony-work-area-choice mt-1"
            disabled={busy}
            onClick={() => run(store.recoverControl)}
          >
            Recover browser control
          </button>
          <p className="text-muted-foreground">
            If recovery cannot finish, close this browser tab.
          </p>
        </div>
      ) : null}
      {busy ? (
        <p aria-live="polite" role="status">
          {state.busy === "stop" || state.busy === "take-over"
            ? "Stopping agent actions…"
            : "Updating browser access…"}
        </p>
      ) : null}
      {!grant && !taskId && !shared ? (
        <p className="text-muted-foreground">
          Open a conversation to approve a browser task.
        </p>
      ) : null}
      {approving && !grant && !shared ? (
        <form
          className="flex flex-col gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (
              !site ||
              !eligible.some((agent) => agent.pubkey === selectedAgent)
            )
              return;
            run(async () => {
              await store.approve(selectedAgent, site);
            });
          }}
        >
          <label htmlFor={agentSelectId}>Agent</label>
          <select
            className="rounded border border-input bg-background px-2 py-1 text-xs"
            id={agentSelectId}
            onChange={(event) => setSelectedAgent(event.target.value)}
            value={selectedAgent}
          >
            <option value="">Choose an agent</option>
            {eligible.map((agent) => (
              <option key={agent.pubkey} value={agent.pubkey}>
                {sanitizeUntrusted(agent.name, 80)}
              </option>
            ))}
          </select>
          {!eligible.length ? (
            <p>No running agent is available for {taskLabel}.</p>
          ) : null}
          <p>
            Allow this agent to use{" "}
            <strong className="break-all">{site}</strong> for {taskLabel}?
          </p>
          <p className="text-muted-foreground">
            Access expires after 15 minutes. Sends, posts, purchases and
            permission changes need your confirmation.
          </p>
          <div className="flex gap-2">
            <button
              className="colony-work-area-choice"
              disabled={
                busy ||
                !eligible.some((agent) => agent.pubkey === selectedAgent)
              }
              type="submit"
            >
              Allow for this task
            </button>
            <button
              className="colony-work-area-choice"
              disabled={busy}
              onClick={() => setApproving(false)}
              type="button"
            >
              Cancel
            </button>
          </div>
        </form>
      ) : null}
      {grant ? (
        <details>
          <summary className="cursor-pointer">Approved sites and files</summary>
          <div className="flex flex-col gap-2 pt-2">
            <p>
              {grant.defaultAccess
                ? `${name} is using this tab. The sites it has used are listed here.`
                : grant.taskId === taskId
                  ? `Approved for ${taskLabel}.`
                  : "Approved for another conversation task."}
            </p>
            <ul className="list-inside list-disc">
              {grant.allowedOrigins.map((origin) => (
                <li className="break-all" key={origin}>
                  {origin}
                </li>
              ))}
            </ul>
            <button
              className="colony-work-area-choice self-start"
              disabled={busy}
              onClick={() =>
                run(async () => {
                  const result = await store.chooseUpload();
                  if (result && !result.cancelled) setUploadReady(grant.id);
                })
              }
              type="button"
            >
              Choose a file for this task
            </button>
            {uploadReady === grant.id ? (
              <p role="status">
                File ready for this task. Uploading still needs your
                confirmation.
              </p>
            ) : null}
          </div>
        </details>
      ) : null}
      {grant
        ? state.requestedSites.map((origin) => (
            <fieldset
              className="flex min-w-0 flex-col gap-2 rounded border border-border p-2"
              key={origin}
            >
              <legend className="sr-only">Site approval</legend>
              <p>
                Allow {name} to use{" "}
                <strong className="break-all">{origin}</strong> for this task?
              </p>
              <button
                className="colony-work-area-choice self-start"
                disabled={busy}
                onClick={() => run(() => store.allowSite(origin))}
                type="button"
              >
                Allow this site
              </button>
            </fieldset>
          ))
        : null}
      {grant
        ? state.pending.map((pending) => (
            <Confirmation
              key={pending.actionId}
              active={active}
              title={browserConfirmationTitle(pending.category)}
              summary={pending.summary}
              sendRuleOrigin={
                [
                  "send_or_post",
                  "enter_submit",
                  "enter_submit_no_form",
                ].includes(pending.category ?? "")
                  ? pending.sendRuleOrigin
                  : undefined
              }
              busy={busy}
              onConfirm={(rememberSendOrigin) =>
                run(() =>
                  store.confirm(
                    pending.actionId,
                    true,
                    rememberSendOrigin ? pending.sendRuleOrigin : undefined,
                  ),
                )
              }
              onReject={() => run(() => store.confirm(pending.actionId, false))}
            />
          ))
        : null}
      {state.log.length ? (
        <details data-testid="browser-action-log">
          <summary className="cursor-pointer">Action log</summary>
          <ol className="flex max-h-40 flex-col gap-1 overflow-auto pt-2">
            {state.log.map((entry) => (
              <li className="break-words" key={entry.seq}>
                <span>
                  {entry.summary ||
                    entry.tool.replaceAll("browser_", "").replaceAll("_", " ")}
                </span>
                <span className="ml-2 text-muted-foreground">
                  {entry.status.replaceAll("_", " ")}
                </span>
              </li>
            ))}
          </ol>
        </details>
      ) : null}
      {state.error ? (
        <div role="alert">
          <p>{state.error}</p>
          <button
            className="colony-work-area-choice mt-1"
            onClick={() => run(store.refresh)}
            type="button"
          >
            Refresh controls
          </button>
        </div>
      ) : null}
    </section>
  );
}

function Confirmation({
  title,
  summary,
  sendRuleOrigin,
  active,
  busy,
  onConfirm,
  onReject,
}: {
  title: string;
  summary: string;
  sendRuleOrigin?: string;
  active: boolean;
  busy: boolean;
  onConfirm: (rememberSendOrigin: boolean) => void;
  onReject: () => void;
}) {
  const rejectRef = React.useRef<HTMLButtonElement>(null);
  const dialogRef = React.useRef<HTMLDivElement>(null);
  const ownedFocus = React.useRef(false);
  const [rememberSendOrigin, setRememberSendOrigin] = React.useState(false);
  React.useLayoutEffect(() => {
    if (!active) return;
    const previous = document.activeElement;
    const dialog = dialogRef.current;
    ownedFocus.current = false;
    const handle = window.requestAnimationFrame(() =>
      rejectRef.current?.focus(),
    );
    return () => {
      window.cancelAnimationFrame(handle);
      if (
        (dialog?.contains(document.activeElement) ||
          // Disabling an in-flight action can blur its button before removal.
          (ownedFocus.current && document.activeElement === document.body)) &&
        previous instanceof HTMLElement &&
        previous.isConnected
      )
        previous.focus({ preventScroll: true });
    };
  }, [active]);
  const titleId = React.useId();
  const textId = React.useId();
  let sendRuleHost: string | null = null;
  try {
    if (sendRuleOrigin) sendRuleHost = new URL(sendRuleOrigin).host;
  } catch {
    sendRuleHost = null;
  }
  return (
    <div
      aria-describedby={textId}
      aria-labelledby={titleId}
      className="flex flex-col gap-2 rounded border border-border bg-popover p-2"
      role="alertdialog"
      data-colony-inline-browser-confirmation="true"
      ref={dialogRef}
      onFocusCapture={() => {
        ownedFocus.current = true;
      }}
    >
      <p className="font-medium" id={titleId}>
        {title}
      </p>
      <div id={textId}>
        <p className="text-muted-foreground">Page text</p>
        <blockquote className="break-words">{summary}</blockquote>
      </div>
      {sendRuleHost ? (
        <label className="flex items-center gap-2">
          <input
            checked={rememberSendOrigin}
            disabled={busy}
            onChange={(event) => setRememberSendOrigin(event.target.checked)}
            type="checkbox"
          />
          <span>
            Don&apos;t ask again for sending on <strong>{sendRuleHost}</strong>
          </span>
        </label>
      ) : null}
      <div className="flex gap-2">
        <button
          className="colony-work-area-choice"
          disabled={busy}
          onClick={() => onConfirm(rememberSendOrigin)}
          type="button"
        >
          Confirm action
        </button>
        <button
          className="colony-work-area-choice"
          disabled={busy}
          onClick={onReject}
          ref={rejectRef}
          type="button"
        >
          Reject
        </button>
      </div>
    </div>
  );
}
