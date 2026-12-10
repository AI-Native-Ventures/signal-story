import * as React from "react";
import { MoreHorizontal, Plus } from "lucide-react";
import { useQueryClient } from "@tanstack/react-query";

import { SettingsOptionGroup } from "@/features/settings/ui/SettingsOptionGroup";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/shared/ui/alert-dialog";
import { Button } from "@/shared/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/shared/ui/dropdown-menu";
import { cn } from "@/shared/lib/cn";
import { WhatsAppAddNumbersDialog } from "./WhatsAppAddNumbersDialog";
import { WhatsAppNumberCapDialog } from "./WhatsAppNumberCapDialog";
import { removeWhatsAppNumber } from "./whatsappNumbersApi";
import {
  whatsappCompanyNoticesApply,
  whatsappHasPerNumberCaps,
  whatsappNumberChip,
  whatsappNumberState,
  whatsappNumberTodayLabel,
  type WhatsAppNumber,
} from "./whatsappNumbers";
import type { WhatsAppStatus } from "./whatsappOutreachModels";
import {
  useWhatsAppNumberPause,
  useWhatsAppRelayUrl,
  whatsappOutreachQueryKeys,
} from "./whatsappOutreachQueries";
import { isWhatsAppEndpointMissing } from "./whatsappRelayError";
import "./whatsappNumbers.css";

function numberInitial(number: WhatsAppNumber): string {
  const first = (number.verifiedName ?? "").trim().charAt(0);
  return first ? first.toLocaleUpperCase() : "W";
}

function numberLabel(number: WhatsAppNumber): string {
  return number.displayPhoneNumber ?? "WhatsApp number";
}

function NumberRow({
  busy,
  canManage,
  canRemove,
  menuAvailable,
  number,
  onCap,
  onPause,
  onRemove,
  ownerPaused,
}: {
  busy: boolean;
  canManage: boolean;
  canRemove: boolean;
  menuAvailable: boolean;
  number: WhatsAppNumber;
  /** Opens the daily cap dialog. Absent on a relay with one company cap. */
  onCap: ((number: WhatsAppNumber) => void) | undefined;
  onPause: (number: WhatsAppNumber, paused: boolean) => void;
  onRemove: (number: WhatsAppNumber) => void;
  ownerPaused: boolean;
}) {
  const state = whatsappNumberState(number, ownerPaused);
  const chip = whatsappNumberChip(state, number.templatesApproved);
  const pausedByOwner = number.pauseReason === "owner";
  const label = numberLabel(number);
  const showToday =
    number.dailyNewChatCap !== null ||
    state.sending ||
    number.newChatsSentToday > 0;
  return (
    <li
      className="c3wa-number-row"
      data-testid={`whatsapp-number-row-${number.connectionId}`}
    >
      <span aria-hidden="true" className="c3wa-number-mark">
        {numberInitial(number)}
      </span>
      <div className="c3wa-number-copy">
        <strong>{label}</strong>
        <span>
          {number.verifiedName ?? "WhatsApp Business"}
          {number.quality === "yellow" ? " · Quality needs attention" : ""}
        </span>
      </div>
      {showToday ? (
        <span className="c3wa-number-today">
          {whatsappNumberTodayLabel(number)}
        </span>
      ) : null}
      <span
        className={cn("c3wa-number-chip", `is-${chip.tone}`)}
        data-testid={`whatsapp-number-chip-${number.connectionId}`}
      >
        <span aria-hidden="true" className="c3wa-number-chip-dot" />
        {chip.label}
      </span>
      {canManage && menuAvailable ? (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <button
              aria-label={`Actions for ${label}`}
              className="c3wa-number-menu-trigger"
              data-testid={`whatsapp-number-menu-${number.connectionId}`}
              disabled={busy}
              type="button"
            >
              <MoreHorizontal aria-hidden="true" size={16} />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="min-w-52">
            <DropdownMenuItem
              onSelect={() => onPause(number, !pausedByOwner)}
              data-testid={`whatsapp-number-pause-${number.connectionId}`}
            >
              {pausedByOwner ? "Resume this number" : "Pause this number"}
            </DropdownMenuItem>
            {onCap ? (
              <DropdownMenuItem
                data-testid={`whatsapp-number-cap-${number.connectionId}`}
                onSelect={() => onCap(number)}
              >
                Daily cap
              </DropdownMenuItem>
            ) : null}
            {canRemove ? (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  className="text-colony-danger"
                  data-testid={`whatsapp-number-remove-${number.connectionId}`}
                  onSelect={() => onRemove(number)}
                >
                  Remove from Signal Story
                </DropdownMenuItem>
              </>
            ) : null}
          </DropdownMenuContent>
        </DropdownMenu>
      ) : null}
    </li>
  );
}

/**
 * The Numbers part of WhatsApp settings: one row per number with its chip and a menu, and the
 * way to add more. Against a relay that reports no `numbers` the one number is shown plainly,
 * with no menu and no "Add numbers".
 */
export function WhatsAppNumbersSection({
  canManage,
  onError,
  onSuccess,
  status,
}: {
  canManage: boolean;
  onError: (message: string) => void;
  onSuccess: (message: string) => void;
  status: WhatsAppStatus;
}) {
  const relayUrl = useWhatsAppRelayUrl();
  const queryClient = useQueryClient();
  const setNumberPaused = useWhatsAppNumberPause();
  const [busyId, setBusyId] = React.useState<string | null>(null);
  const [adding, setAdding] = React.useState(false);
  const [removing, setRemoving] = React.useState<WhatsAppNumber | null>(null);
  const [removeBusy, setRemoveBusy] = React.useState(false);
  const [removeError, setRemoveError] = React.useState("");
  const [endpointMissing, setEndpointMissing] = React.useState(false);
  const [capping, setCapping] = React.useState<WhatsAppNumber | null>(null);

  const numbers = status.numbers;
  const perNumberControls = status.numbersReported;
  const canAdd = canManage && perNumberControls && !endpointMissing;
  const canRemove = !endpointMissing && numbers.length > 1;
  const perNumberCaps = whatsappHasPerNumberCaps(numbers, perNumberControls);

  async function pause(number: WhatsAppNumber, paused: boolean) {
    if (busyId) return;
    setBusyId(number.connectionId);
    onError("");
    try {
      await setNumberPaused(number.connectionId, paused);
      onSuccess(
        paused
          ? `${numberLabel(number)} is paused.`
          : `${numberLabel(number)} is sending again.`,
      );
    } catch (error) {
      onError(
        `The relay did not ${paused ? "pause" : "resume"} ${numberLabel(number)}. ${
          error instanceof Error ? error.message : "Try again."
        }`,
      );
    } finally {
      setBusyId(null);
    }
  }

  async function remove() {
    if (!removing || !relayUrl || removeBusy) return;
    const target = removing;
    setRemoveBusy(true);
    setRemoveError("");
    try {
      await removeWhatsAppNumber(relayUrl, target.connectionId);
      await queryClient.invalidateQueries({
        queryKey: whatsappOutreachQueryKeys.all,
      });
      setRemoving(null);
      onSuccess(
        `${numberLabel(target)} is removed. Its chats stay in Signal Story.`,
      );
    } catch (error) {
      if (isWhatsAppEndpointMissing(error)) setEndpointMissing(true);
      setRemoveError(
        error instanceof Error
          ? error.message
          : "Could not remove this number.",
      );
    } finally {
      setRemoveBusy(false);
    }
  }

  return (
    <section
      aria-labelledby="wa-numbers-title"
      className="c3wa-numbers"
      id="wa-number"
    >
      <header className="c3wa-numbers-head">
        <h2 className="c3wa-eyebrow" id="wa-numbers-title">
          {numbers.length === 1 ? "Number" : "Numbers"}
        </h2>
        {canAdd ? (
          <Button
            data-testid="whatsapp-add-numbers"
            onClick={() => setAdding(true)}
            size="sm"
            type="button"
            variant="outline"
          >
            <Plus aria-hidden="true" size={14} />
            Add numbers
          </Button>
        ) : null}
      </header>
      <SettingsOptionGroup className="c3wa-group">
        <ul aria-labelledby="wa-numbers-title" className="c3wa-number-list">
          {numbers.map((number) => (
            <NumberRow
              busy={busyId !== null}
              canManage={canManage}
              canRemove={canRemove}
              key={number.connectionId}
              menuAvailable={perNumberControls && !endpointMissing}
              number={number}
              onCap={perNumberCaps ? setCapping : undefined}
              onPause={(target, paused) => void pause(target, paused)}
              onRemove={(target) => {
                setRemoveError("");
                setRemoving(target);
              }}
              ownerPaused={status.ownerPaused}
            />
          ))}
        </ul>
        {status.issues.length && whatsappCompanyNoticesApply(status) ? (
          <div className="c3wa-issue-list" role="status">
            {status.issues.map((issue) => (
              <p key={`${issue.code}:${issue.at}`}>{issue.message}</p>
            ))}
          </div>
        ) : null}
      </SettingsOptionGroup>

      <SettingsOptionGroup className="c3wa-group">
        <dl className="c3wa-number-details">
          <dt>Replies go to</dt>
          <dd>
            <a
              href={
                status.outreachChannelId
                  ? `/channels/${status.outreachChannelId}`
                  : undefined
              }
            >
              #Outreach
            </a>
            <span className="c3wa-detail-hint">
              · private, only in Signal Story
            </span>
          </dd>
          <dt>Connection</dt>
          <dd>WhatsApp Cloud API · verified business</dd>
        </dl>
      </SettingsOptionGroup>

      {capping ? (
        <WhatsAppNumberCapDialog
          number={capping}
          onClose={() => setCapping(null)}
          onSaved={onSuccess}
        />
      ) : null}

      {adding ? (
        <WhatsAppAddNumbersDialog
          onClose={() => setAdding(false)}
          onEndpointMissing={() => {
            setEndpointMissing(true);
            setAdding(false);
          }}
          onSuccess={onSuccess}
        />
      ) : null}

      <AlertDialog
        onOpenChange={(open) => {
          if (!open && !removeBusy) setRemoving(null);
        }}
        open={removing !== null}
      >
        <AlertDialogContent data-testid="whatsapp-number-remove-dialog">
          <AlertDialogHeader>
            <AlertDialogTitle>
              Remove {removing ? numberLabel(removing) : "this number"} from
              Signal Story?
            </AlertDialogTitle>
            <AlertDialogDescription>
              Signal Story stops sending from this number. Its chats and history
              stay here. You can add it again later.
            </AlertDialogDescription>
          </AlertDialogHeader>
          {removeError ? <p role="alert">{removeError}</p> : null}
          <AlertDialogFooter>
            <AlertDialogCancel asChild>
              <Button
                disabled={removeBusy}
                size="sm"
                type="button"
                variant="outline"
              >
                Cancel
              </Button>
            </AlertDialogCancel>
            <Button
              data-testid="whatsapp-number-remove-confirm"
              disabled={removeBusy}
              onClick={() => void remove()}
              size="sm"
              type="button"
              variant="destructive"
            >
              {removeBusy ? "Removing…" : "Remove"}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}
