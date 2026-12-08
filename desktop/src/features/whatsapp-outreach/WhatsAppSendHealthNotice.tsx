import type * as React from "react";

import { Button } from "@/shared/ui/button";
import { WhatsAppResumeAndRetryAction } from "./WhatsAppRetryActions";
import { whatsappCompanyNoticesApply } from "./whatsappNumbers";
import type { WhatsAppContact, WhatsAppStatus } from "./whatsappOutreachModels";

type HealthProps = {
  canManage: boolean;
  status: WhatsAppStatus;
};

export function accountRecoveryCount(status: WhatsAppStatus | undefined) {
  return Math.max(
    status?.accountRetryCount ?? 0,
    status?.sendHealth?.waitingCount ?? 0,
  );
}

/**
 * One short line with the rest behind "Details". A notice sits above every Outreach tab, so
 * it must never push the tab's own content down the screen or repeat itself as a paragraph.
 */
function Notice({
  actions,
  children,
  summary,
  testId,
  tone,
}: {
  actions?: React.ReactNode;
  children: React.ReactNode;
  summary: React.ReactNode;
  testId: string;
  tone: "stop" | "note";
}) {
  return (
    <section
      className={`c3wa-notice is-${tone}`}
      data-testid={testId}
      role={tone === "stop" ? "alert" : "status"}
    >
      <details className="c3wa-notice-disclosure">
        <summary>
          <span aria-hidden="true" className="c3wa-notice-dot" />
          <span className="c3wa-notice-summary">{summary}</span>
          <span className="c3wa-notice-more">Details</span>
        </summary>
        <div className="c3wa-notice-body">{children}</div>
      </details>
      {actions ? <div className="c3wa-notice-actions">{actions}</div> : null}
    </section>
  );
}

function DeliveryHealthSummary({ status }: { status: WhatsAppStatus }) {
  const count = status.healthSummary.notDeliveredByMeta;
  if (count < 1) return null;
  return (
    <Notice
      summary={
        <strong>
          {count} {count === 1 ? "message was" : "messages were"} not delivered
          by Meta.
        </strong>
      }
      testId="whatsapp-delivery-health-summary"
      tone="note"
    >
      <p>
        Meta is limiting marketing delivery to some recipients. Review the
        failed chats before changing your template or number strategy.
      </p>
    </Notice>
  );
}

/**
 * Owner/admin notice at the top of every Outreach destination. `showStop` is false where the
 * same stop is already shown as a card (Needs you, when there is something to press).
 */
export function WhatsAppSendHealthBanner({
  canManage,
  showStop = true,
  status,
}: HealthProps & { showStop?: boolean }) {
  // One number's stop is told on that number's row; the company banner is for when none sends.
  const health = whatsappCompanyNoticesApply(status) ? status.sendHealth : null;
  const resumeCount = health
    ? Math.max(health.waitingCount, status.accountRetryCount)
    : status.accountRetryCount;
  if (!canManage || (!health && status.healthSummary.notDeliveredByMeta < 1)) {
    return null;
  }
  const metaLink = health?.fixUrl ? (
    <Button asChild size="sm" type="button" variant="outline">
      <a href={health.fixUrl} rel="noreferrer" target="_blank">
        Open Meta settings
      </a>
    </Button>
  ) : null;
  return (
    <div className="c3wa-notices">
      {health && showStop ? (
        <Notice
          // Something to press stays in sight. A stop that lifts by itself has nothing to
          // press, so its link waits with the explanation.
          actions={
            resumeCount > 0 ? (
              <>
                {metaLink}
                <WhatsAppResumeAndRetryAction count={resumeCount} />
              </>
            ) : null
          }
          summary={health.banner}
          testId="whatsapp-send-health-banner"
          tone="stop"
        >
          <p>{health.message}</p>
          {health.fixSteps.length ? (
            <ol>
              {health.fixSteps.map((step) => (
                <li key={step}>{step}</li>
              ))}
            </ol>
          ) : null}
          {resumeCount > 0 ? null : metaLink}
        </Notice>
      ) : null}
      <DeliveryHealthSummary status={status} />
    </div>
  );
}

/** A Needs You card uses the existing batch-card treatment, without creating a new board. */
export function WhatsAppSendHealthNeedsCard({
  canManage,
  status,
}: HealthProps) {
  const health = whatsappCompanyNoticesApply(status) ? status.sendHealth : null;
  const resumeCount = health
    ? Math.max(health.waitingCount, status.accountRetryCount)
    : status.accountRetryCount;
  if (!canManage || !health) return null;
  return (
    <article
      className="c3wa-desk-batch"
      data-testid="outreach-needs-send-health"
    >
      <div className="c3wa-desk-batch-head">
        <span aria-hidden="true" className="c3wa-desk-batch-avatar">
          !
        </span>
        <div>
          <p className="c3wa-desk-prepared-at">WhatsApp needs your attention</p>
          <h2>WhatsApp stopped sending</h2>
        </div>
        <span className="c3wa-desk-batch-kind">Send health</span>
      </div>
      <p>{health.banner}</p>
      {health.fixSteps.length ? (
        <ul className="c3wa-desk-quick-replies" aria-label="How to fix Meta">
          {health.fixSteps.map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ul>
      ) : null}
      <div className="c3wa-desk-actions">
        {health.fixUrl ? (
          <Button asChild size="sm" type="button" variant="outline">
            <a href={health.fixUrl} rel="noreferrer" target="_blank">
              Open Meta settings
            </a>
          </Button>
        ) : null}
        {resumeCount > 0 ? (
          <WhatsAppResumeAndRetryAction count={resumeCount} />
        ) : null}
      </div>
    </article>
  );
}

/** Plain per-contact explanation for a recipient-level Meta delivery refusal. */
export function WhatsAppContactPauseNotice({
  contact,
}: {
  contact: WhatsAppContact;
}) {
  return (
    <div className="c3wa-contact-lock" role="status">
      <strong>
        {contact.deliveryFailure
          ? "This contact is paused by Meta."
          : "This contact is paused."}
      </strong>
      <span>
        {contact.deliveryFailure?.summary ??
          contact.pauseReason ??
          "Sending is paused for this contact."}
      </span>
    </div>
  );
}
