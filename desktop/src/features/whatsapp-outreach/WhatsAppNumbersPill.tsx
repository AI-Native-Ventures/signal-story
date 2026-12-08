import * as React from "react";
import { ChevronDown } from "lucide-react";

import { Button } from "@/shared/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/shared/ui/popover";
import { cn } from "@/shared/lib/cn";
import {
  summariseWhatsAppNumbers,
  whatsappNumberChip,
  whatsappNumberState,
  whatsappPausedPillLabel,
} from "./whatsappNumbers";
import type { WhatsAppStatus } from "./whatsappOutreachModels";
import "./whatsappNumbers.css";

/**
 * The Outreach header's sending pill for a company with several numbers. It speaks up only
 * when some numbers are paused and others still send; when every number is paused the
 * existing send-health notice and pause controls already say so.
 */
export function WhatsAppNumbersPill({
  onOpenSettings,
  status,
}: {
  onOpenSettings: () => void;
  status: WhatsAppStatus;
}) {
  const [open, setOpen] = React.useState(false);
  const summary = summariseWhatsAppNumbers(status.numbers, status.ownerPaused);
  if (!summary.partlyPaused) return null;
  const fixUrl = status.sendHealth?.fixUrl ?? null;
  return (
    <Popover onOpenChange={setOpen} open={open}>
      <PopoverTrigger asChild>
        <button
          aria-expanded={open}
          aria-haspopup="dialog"
          className="c3wa-numbers-pill"
          data-testid="whatsapp-numbers-pill"
          type="button"
        >
          <span aria-hidden="true" className="c3wa-numbers-pill-dot" />
          {whatsappPausedPillLabel(summary.paused.length)}
          <ChevronDown aria-hidden="true" size={14} />
        </button>
      </PopoverTrigger>
      <PopoverContent
        align="end"
        aria-label="WhatsApp numbers"
        className="c3wa-numbers-popover c3wa-root"
        data-testid="whatsapp-numbers-popover"
        style={{ width: "min(26rem, calc(100vw - 2rem))" }}
      >
        <h2 className="c3wa-numbers-popover-title">
          {summary.sendingCount} of {summary.total} numbers sending
        </h2>
        <p className="c3wa-numbers-popover-note">
          New chats go out from the numbers that are sending. Replies in a
          paused number's chats wait for it.
        </p>
        <ul className="c3wa-numbers-popover-list">
          {status.numbers.map((number) => {
            const state = whatsappNumberState(number, status.ownerPaused);
            const chip = whatsappNumberChip(state);
            return (
              <li
                data-testid={`whatsapp-numbers-popover-row-${number.connectionId}`}
                key={number.connectionId}
              >
                <span
                  aria-hidden="true"
                  className={cn(
                    "c3wa-numbers-popover-dot",
                    state.sending ? "is-green" : `is-${chip.tone}`,
                  )}
                />
                <span className="c3wa-numbers-popover-number">
                  {number.displayPhoneNumber ?? "WhatsApp number"}
                </span>
                {state.sending ? (
                  <span className="c3wa-numbers-popover-today">
                    {number.newChatsSentToday} today
                  </span>
                ) : (
                  <span
                    className={cn(
                      "c3wa-numbers-popover-reason",
                      `is-${chip.tone}`,
                    )}
                  >
                    {chip.label}
                  </span>
                )}
              </li>
            );
          })}
        </ul>
        <p className="c3wa-numbers-popover-total">
          <span>Sent today, all numbers</span>
          <strong>
            {status.newChatsSentToday} of {status.dailyNewChatCap}
          </strong>
        </p>
        <div className="c3wa-numbers-popover-actions">
          {fixUrl ? (
            <Button asChild size="sm" type="button" variant="outline">
              <a href={fixUrl} rel="noreferrer" target="_blank">
                Open Meta settings
              </a>
            </Button>
          ) : null}
          <Button
            data-testid="whatsapp-numbers-popover-settings"
            onClick={() => {
              setOpen(false);
              onOpenSettings();
            }}
            size="sm"
            type="button"
            variant="ghost"
          >
            WhatsApp settings
          </Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
