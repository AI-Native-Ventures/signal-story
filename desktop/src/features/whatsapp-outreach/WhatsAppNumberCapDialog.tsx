import * as React from "react";

import { Button } from "@/shared/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/shared/ui/dialog";
import { useWhatsAppNumberCap } from "./whatsappOutreachQueries";
import type { WhatsAppNumber } from "./whatsappNumbers";
import "./whatsappNumbers.css";

const MAX_CAP = 1000;

/**
 * Sets one number's daily cap on new chats. Each number counts and spreads its own cap, so a
 * busy number can be given more than a quiet one. Replies are never capped.
 */
export function WhatsAppNumberCapDialog({
  number,
  onClose,
  onSaved,
}: {
  number: WhatsAppNumber;
  onClose: () => void;
  onSaved: (message: string) => void;
}) {
  const setCap = useWhatsAppNumberCap();
  const label = number.displayPhoneNumber ?? "this number";
  const [draft, setDraft] = React.useState(
    String(number.dailyNewChatCap ?? 30),
  );
  const [busy, setBusy] = React.useState(false);
  const [error, setError] = React.useState("");

  async function save(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const cap = Number(draft);
    if (
      draft.trim() === "" ||
      !Number.isInteger(cap) ||
      cap < 0 ||
      cap > MAX_CAP
    ) {
      setError("Choose a daily cap from 0 to 1,000.");
      return;
    }
    setBusy(true);
    setError("");
    try {
      await setCap(number.connectionId, cap);
      onSaved(`Daily cap for ${label} is ${cap}.`);
      onClose();
    } catch (saveError) {
      setError(
        saveError instanceof Error
          ? saveError.message
          : "Could not save the daily cap.",
      );
      setBusy(false);
    }
  }

  return (
    <Dialog
      onOpenChange={(open) => {
        if (!open && !busy) onClose();
      }}
      open
    >
      <DialogContent
        className="max-w-md"
        data-testid="whatsapp-number-cap-dialog"
      >
        <form
          className="c3wa-root c3wa-cap-dialog"
          noValidate
          onSubmit={(event) => void save(event)}
        >
          <DialogTitle className="c3wa-add-title">Daily cap</DialogTitle>
          <DialogDescription className="c3wa-cap-dialog-note">
            How many new chats {label} may start each day. Replies are never
            capped.
          </DialogDescription>
          <div className="cs-field">
            <label className="cs-label" htmlFor="wa-number-cap">
              New chats per day for {label}
            </label>
            <input
              aria-describedby={error ? "wa-number-cap-error" : undefined}
              aria-invalid={error ? true : undefined}
              className="cs-input"
              data-testid="whatsapp-number-cap-input"
              id="wa-number-cap"
              inputMode="numeric"
              max={MAX_CAP}
              min={0}
              onChange={(event) => setDraft(event.currentTarget.value)}
              type="number"
              value={draft}
            />
          </div>
          {error ? (
            <p className="c3wa-add-error" id="wa-number-cap-error" role="alert">
              {error}
            </p>
          ) : null}
          <div className="c3wa-add-footer">
            <span className="c3wa-composer-spacer" />
            <Button
              disabled={busy}
              onClick={onClose}
              type="button"
              variant="outline"
            >
              Cancel
            </Button>
            <Button
              data-testid="whatsapp-number-cap-save"
              disabled={busy}
              type="submit"
            >
              {busy ? "Saving…" : "Save"}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
