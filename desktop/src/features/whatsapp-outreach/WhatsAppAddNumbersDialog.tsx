import * as React from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link2 } from "lucide-react";

import { Button } from "@/shared/ui/button";
import { Checkbox } from "@/shared/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/shared/ui/dialog";
import {
  addWhatsAppNumbers,
  loadAvailableWhatsAppNumbers,
} from "./whatsappNumbersApi";
import {
  parseWhatsAppAccountIds,
  whatsappAccountLookupMessage,
  whatsappTemplatesResultLine,
  WABA_NOT_VISIBLE_CODE,
  type WhatsAppAvailableAccount,
  type WhatsAppAvailableNumber,
} from "./whatsappNumbers";
import {
  useWhatsAppRelayUrl,
  whatsappOutreachQueryKeys,
} from "./whatsappOutreachQueries";
import {
  isWhatsAppEndpointMissing,
  relayErrorDetails,
} from "./whatsappRelayError";
import "./whatsappNumbers.css";

type Row = Readonly<{
  wabaId: string;
  number: WhatsAppAvailableNumber;
}>;

function rowKey(row: Row): string {
  return `${row.wabaId}:${row.number.phoneNumberId}`;
}

function rowsOf(accounts: readonly WhatsAppAvailableAccount[]): Row[] {
  return accounts.flatMap((account) =>
    account.numbers.map((number) => ({ wabaId: account.wabaId, number })),
  );
}

/** A number can be picked when it is ready in Meta and not yet in Colony. */
function pickable(row: Row): boolean {
  return row.number.ready && row.number.connectionId === null;
}

/** Numbers to pick first, then those already in Colony, then those not ready in Meta. */
function byPickOrder(
  numbers: readonly WhatsAppAvailableNumber[],
): WhatsAppAvailableNumber[] {
  const rank = (number: WhatsAppAvailableNumber) =>
    number.connectionId !== null ? 1 : number.ready ? 0 : 2;
  return [...numbers].sort((left, right) => rank(left) - rank(right));
}

function connectLabel(count: number): string {
  return count === 1 ? "Connect 1 number" : `Connect ${count} numbers`;
}

function NumberChoice({
  checked,
  connected,
  error,
  onToggle,
  result,
  row,
}: {
  checked: boolean;
  /** Connected a moment ago by this dialog; the list is not read again until it closes. */
  connected: boolean;
  error: string | undefined;
  onToggle: () => void;
  /** How the number's templates fared when this dialog connected it. */
  result: string | undefined;
  row: Row;
}) {
  const { number } = row;
  const inColony = number.connectionId !== null || connected;
  const disabled = !pickable(row) || connected;
  const id = `wa-add-${row.wabaId}-${number.phoneNumberId}`;
  const noteId = `${id}-note`;
  const errorId = `${id}-error`;
  const note = inColony
    ? "In Signal Story"
    : !number.ready
      ? "Finish setup in Meta"
      : null;
  return (
    <li
      className="c3wa-add-row"
      data-testid={`whatsapp-add-row-${number.phoneNumberId}`}
    >
      <Checkbox
        aria-describedby={error ? errorId : note ? noteId : undefined}
        checked={inColony || checked}
        disabled={disabled}
        id={id}
        onCheckedChange={onToggle}
      />
      <label className="c3wa-add-label" htmlFor={id}>
        <span aria-hidden="true" className="c3wa-number-mark">
          {(number.verifiedName ?? "W").trim().charAt(0).toLocaleUpperCase() ||
            "W"}
        </span>
        <span className="c3wa-number-copy">
          <strong>{number.displayPhoneNumber}</strong>
          <span>{number.verifiedName ?? "WhatsApp Business"}</span>
        </span>
      </label>
      {note ? (
        <span className="c3wa-add-note" id={noteId}>
          {note}
        </span>
      ) : null}
      {result ? (
        <p
          className="c3wa-add-result"
          data-testid={`whatsapp-add-result-${number.phoneNumberId}`}
          role="status"
        >
          {result}
        </p>
      ) : null}
      {error ? (
        <p
          className="c3wa-add-error"
          data-testid={`whatsapp-add-error-${number.phoneNumberId}`}
          id={errorId}
          role="alert"
        >
          {error}
        </p>
      ) : null}
    </li>
  );
}

/**
 * Adds numbers from Meta. It lists what Meta shows for the accounts Colony already uses,
 * ticks the ready ones, and can look up another WhatsApp account by its id. Each number
 * connects or fails on its own, with the reason shown on its row.
 */
export function WhatsAppAddNumbersDialog({
  onClose,
  onEndpointMissing,
  onSuccess,
}: {
  onClose: () => void;
  /** The relay answered 404: it cannot add numbers. */
  onEndpointMissing: () => void;
  onSuccess: (message: string) => void;
}) {
  const relayUrl = useWhatsAppRelayUrl();
  const queryClient = useQueryClient();
  const availableQuery = useQuery({
    enabled: relayUrl !== null,
    gcTime: 0,
    queryFn: async () => {
      if (!relayUrl) throw new Error("The active community relay is missing.");
      return loadAvailableWhatsAppNumbers(relayUrl);
    },
    queryKey: [...whatsappOutreachQueryKeys.all, relayUrl, "available-numbers"],
    retry: false,
    staleTime: 0,
  });
  const [extraAccounts, setExtraAccounts] = React.useState<
    readonly WhatsAppAvailableAccount[]
  >([]);
  /** Keys the person changed from the default. A ready number starts ticked. */
  const [overrides, setOverrides] = React.useState<
    ReadonlyMap<string, boolean>
  >(new Map());
  const [rowErrors, setRowErrors] = React.useState<ReadonlyMap<string, string>>(
    new Map(),
  );
  const [connectedKeys, setConnectedKeys] = React.useState<ReadonlySet<string>>(
    new Set(),
  );
  const [showOther, setShowOther] = React.useState(false);
  const [wabaDraft, setWabaDraft] = React.useState("");
  const [connectedLines, setConnectedLines] = React.useState<
    ReadonlyMap<string, string>
  >(new Map());
  const [keyDraft, setKeyDraft] = React.useState("");
  const [lookupBusy, setLookupBusy] = React.useState(false);
  const [lookupErrors, setLookupErrors] = React.useState<readonly string[]>([]);
  const [connecting, setConnecting] = React.useState(false);
  const [formError, setFormError] = React.useState("");
  /** Access keys typed for another account. Held here only until the dialog closes. */
  const accountKeys = React.useRef(new Map<string, string>());

  React.useEffect(() => {
    if (isWhatsAppEndpointMissing(availableQuery.error)) onEndpointMissing();
  }, [availableQuery.error, onEndpointMissing]);

  React.useEffect(
    () => () => {
      accountKeys.current.clear();
    },
    [],
  );

  const accounts = React.useMemo(() => {
    const merged = new Map<string, WhatsAppAvailableAccount>();
    for (const account of [...(availableQuery.data ?? []), ...extraAccounts]) {
      merged.set(account.wabaId, account);
    }
    return [...merged.values()];
  }, [availableQuery.data, extraAccounts]);
  const rows = React.useMemo(() => rowsOf(accounts), [accounts]);

  function isChecked(row: Row): boolean {
    if (!pickable(row) || connectedKeys.has(rowKey(row))) return false;
    return overrides.get(rowKey(row)) ?? true;
  }

  const selected = rows.filter(
    (row) => isChecked(row) && !connectedKeys.has(rowKey(row)),
  );

  function toggle(row: Row) {
    setOverrides((current) => {
      const next = new Map(current);
      next.set(rowKey(row), !isChecked(row));
      return next;
    });
  }

  async function lookUp(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!relayUrl || lookupBusy) return;
    const { ids, invalid } = parseWhatsAppAccountIds(wabaDraft);
    if (ids.length === 0 || invalid.length > 0) {
      setLookupErrors([
        invalid.length > 0
          ? `Account IDs are numbers only. Check: ${invalid.join(", ")}.`
          : "Enter a WhatsApp account ID, numbers only.",
      ]);
      return;
    }
    const accessToken = keyDraft.trim() || undefined;
    setLookupBusy(true);
    setLookupErrors([]);
    try {
      const found: WhatsAppAvailableAccount[] = [];
      const errors: string[] = [];
      try {
        found.push(
          ...(await loadAvailableWhatsAppNumbers(relayUrl, {
            wabaIds: ids,
            accessToken,
          })),
        );
      } catch (error) {
        if (isWhatsAppEndpointMissing(error)) {
          onEndpointMissing();
          return;
        }
        const code = relayErrorDetails(error).code;
        if (ids.length === 1 || code !== WABA_NOT_VISIBLE_CODE) {
          errors.push(
            whatsappAccountLookupMessage(
              code,
              error instanceof Error
                ? error.message
                : "Could not look that up.",
            ),
          );
        } else {
          // One account in the list is hidden from Colony's key. Ask one by one so the
          // others still show and the message names the one that failed.
          for (const wabaId of ids) {
            try {
              found.push(
                ...(await loadAvailableWhatsAppNumbers(relayUrl, {
                  wabaIds: [wabaId],
                  accessToken,
                })),
              );
            } catch (single) {
              errors.push(
                `${wabaId}: ${whatsappAccountLookupMessage(
                  relayErrorDetails(single).code,
                  single instanceof Error
                    ? single.message
                    : "Could not look that up.",
                )}`,
              );
            }
          }
        }
      }
      if (accessToken) {
        for (const account of found) {
          accountKeys.current.set(account.wabaId, accessToken);
        }
      }
      if (found.length > 0) {
        setExtraAccounts((current) => [
          ...current.filter(
            (account) =>
              !found.some((entry) => entry.wabaId === account.wabaId),
          ),
          ...found,
        ]);
        setKeyDraft("");
      }
      if (errors.length === 0) setWabaDraft("");
      else
        setWabaDraft(
          ids
            .filter((id) => !found.some((entry) => entry.wabaId === id))
            .join("\n"),
        );
      if (errors.length === 0 && found.every((a) => a.numbers.length === 0)) {
        errors.push("Those accounts have no WhatsApp numbers yet.");
      }
      setLookupErrors(errors);
    } finally {
      setLookupBusy(false);
    }
  }

  async function connect() {
    if (!relayUrl || connecting || selected.length === 0) return;
    setConnecting(true);
    setFormError("");
    const nextErrors = new Map<string, string>();
    const nextConnected = new Set(connectedKeys);
    const nextLines = new Map(connectedLines);
    let connectedCount = 0;
    try {
      const byAccount = new Map<string, Row[]>();
      for (const row of selected) {
        byAccount.set(row.wabaId, [...(byAccount.get(row.wabaId) ?? []), row]);
      }
      for (const [wabaId, accountRows] of byAccount) {
        try {
          const results = await addWhatsAppNumbers(relayUrl, {
            wabaId,
            phoneNumberIds: accountRows.map((row) => row.number.phoneNumberId),
            accessToken: accountKeys.current.get(wabaId),
          });
          for (const row of accountRows) {
            const result = results.find(
              (entry) => entry.phoneNumberId === row.number.phoneNumberId,
            );
            if (result?.ok) {
              nextConnected.add(rowKey(row));
              nextLines.set(rowKey(row), whatsappTemplatesResultLine(result));
              connectedCount += 1;
            } else {
              nextErrors.set(
                rowKey(row),
                result?.message ??
                  "Signal Story could not connect this number.",
              );
            }
          }
        } catch (error) {
          if (isWhatsAppEndpointMissing(error)) {
            onEndpointMissing();
            return;
          }
          const message =
            error instanceof Error
              ? error.message
              : "Signal Story could not connect these numbers.";
          for (const row of accountRows) nextErrors.set(rowKey(row), message);
        }
      }
    } finally {
      setConnecting(false);
    }
    setRowErrors(nextErrors);
    setConnectedKeys(nextConnected);
    setConnectedLines(nextLines);
    if (connectedCount > 0) {
      setShowOther(false);
      onSuccess(
        connectedCount === 1
          ? "1 number connected."
          : `${connectedCount} numbers connected.`,
      );
      await queryClient.invalidateQueries({
        queryKey: whatsappOutreachQueryKeys.all,
      });
    }
    if (nextErrors.size > 0 && connectedCount > 0) {
      setFormError(
        `${connectedCount} connected. Fix the rest below, then connect again.`,
      );
    }
  }

  const loading = availableQuery.isPending && !availableQuery.isError;
  const listError =
    availableQuery.isError && !isWhatsAppEndpointMissing(availableQuery.error)
      ? whatsappAccountLookupMessage(
          relayErrorDetails(availableQuery.error).code,
          availableQuery.error instanceof Error
            ? availableQuery.error.message
            : "Could not read your numbers from Meta.",
        )
      : "";

  return (
    <Dialog
      onOpenChange={(open) => {
        if (!open && !connecting) onClose();
      }}
      open
    >
      <DialogContent
        className="max-w-[40rem]"
        data-testid="whatsapp-add-numbers-dialog"
      >
        <div className="c3wa-root c3wa-add-numbers">
          <DialogTitle className="c3wa-add-title">Add numbers</DialogTitle>
          <DialogDescription className="c3wa-sr-only">
            Choose the WhatsApp numbers from Meta that Signal Story should send
            from.
          </DialogDescription>
          {loading ? (
            <p aria-busy="true" className="c3wa-add-status" role="status">
              Looking in your Meta account…
            </p>
          ) : null}
          {listError ? (
            <p className="c3wa-add-error" role="alert">
              {listError}
            </p>
          ) : null}
          {accounts.map((account, index) => (
            <section
              aria-label={
                index === 0
                  ? "In your Meta account"
                  : `WhatsApp account ${account.wabaId}`
              }
              className="c3wa-add-group"
              key={account.wabaId}
            >
              <h3 className="c3wa-eyebrow">
                {index === 0
                  ? "In your Meta account"
                  : `Account ${account.wabaId}`}
              </h3>
              <ul className="c3wa-add-list">
                {byPickOrder(account.numbers).map((number) => {
                  const row = { wabaId: account.wabaId, number };
                  return (
                    <NumberChoice
                      checked={isChecked(row)}
                      connected={connectedKeys.has(rowKey(row))}
                      error={rowErrors.get(rowKey(row))}
                      key={rowKey(row)}
                      onToggle={() => toggle(row)}
                      result={connectedLines.get(rowKey(row))}
                      row={row}
                    />
                  );
                })}
                {account.numbers.length === 0 ? (
                  <li className="c3wa-add-empty">
                    No numbers in this account yet.
                  </li>
                ) : null}
              </ul>
            </section>
          ))}
          {!loading &&
          !listError &&
          accounts.length > 0 &&
          !rows.some(pickable) ? (
            <p
              className="c3wa-add-status"
              data-testid="whatsapp-add-nothing-more"
            >
              No other numbers in this account. Each new number can sit in its
              own WhatsApp account: use Another Meta account and paste their
              account IDs.
            </p>
          ) : null}
          {!loading && !listError && accounts.length === 0 ? (
            <p className="c3wa-add-status">
              Meta shows no WhatsApp numbers for this business yet.
            </p>
          ) : null}
          {showOther ? (
            <form
              className="c3wa-add-other"
              data-testid="whatsapp-add-other-form"
              onSubmit={(event) => void lookUp(event)}
            >
              <div className="cs-field">
                <label className="cs-label" htmlFor="wa-add-waba">
                  WhatsApp account IDs
                </label>
                <textarea
                  autoComplete="off"
                  className="cs-input c3wa-add-ids"
                  data-testid="wa-add-waba"
                  id="wa-add-waba"
                  onChange={(event) => setWabaDraft(event.currentTarget.value)}
                  placeholder="One or more, numbers only. Separate with spaces, commas or new lines."
                  rows={4}
                  value={wabaDraft}
                />
              </div>
              <div className="cs-field">
                <label className="cs-label" htmlFor="wa-add-key">
                  Access key (optional)
                </label>
                <input
                  autoComplete="off"
                  className="cs-input"
                  data-testid="wa-add-key"
                  id="wa-add-key"
                  onChange={(event) => setKeyDraft(event.currentTarget.value)}
                  placeholder="Only if Signal Story's key cannot see it"
                  type="password"
                  value={keyDraft}
                />
              </div>
              <Button
                disabled={lookupBusy || !wabaDraft.trim()}
                size="sm"
                type="submit"
                variant="outline"
              >
                {lookupBusy ? "Looking…" : "Look up"}
              </Button>
              {lookupErrors.length > 0 ? (
                <div
                  className="c3wa-add-error"
                  data-testid="whatsapp-add-lookup-error"
                  role="alert"
                >
                  {lookupErrors.map((message) => (
                    <p key={message}>{message}</p>
                  ))}
                </div>
              ) : null}
            </form>
          ) : null}
          {formError ? (
            <p className="c3wa-add-error" role="alert">
              {formError}
            </p>
          ) : null}
          <div className="c3wa-add-footer">
            <Button
              aria-expanded={showOther}
              className="c3wa-add-other-toggle"
              onClick={() => setShowOther((open) => !open)}
              size="sm"
              type="button"
              variant="ghost"
            >
              <Link2 aria-hidden="true" size={14} />
              Another Meta account
            </Button>
            <span className="c3wa-composer-spacer" />
            {connectedKeys.size > 0 && selected.length === 0 ? (
              <Button
                data-testid="whatsapp-add-done"
                onClick={onClose}
                type="button"
              >
                Done
              </Button>
            ) : (
              <>
                <Button
                  disabled={connecting}
                  onClick={onClose}
                  type="button"
                  variant="outline"
                >
                  {connectedKeys.size > 0 ? "Close" : "Cancel"}
                </Button>
                <Button
                  data-testid="whatsapp-add-connect"
                  disabled={connecting || selected.length === 0}
                  onClick={() => void connect()}
                  type="button"
                >
                  {connecting ? "Connecting…" : connectLabel(selected.length)}
                </Button>
              </>
            )}
          </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
