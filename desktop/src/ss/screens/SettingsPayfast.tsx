import { t } from "@signal-story/i18n";
import {
  Button,
  Card,
  FactRows,
  NumberField,
  Notice,
  SettingRow,
  SettingsLayout,
  StatusBadge,
  Switch,
  VisuallyHidden,
  WithUnit,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import type {
  SettingsPayfastPatch,
  SettingsPayfastVm,
} from "./SettingsPayfast.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { isForbiddenError } from "./settingsSave.ts";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsPayfast: the PayFast connection, which payment methods are on, and what happens when a payment fails.
// Library components throughout; the frame is the library's SettingsLayout.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsPayfastScreenProps = {
  vm: SettingsPayfastVm;
  /**
   * Called once with everything changed since the last save, keyed by setting key
   * (`{ "payfast.debit_order_enabled": false }`), when Save is clicked. The bar and the edits stay until the promise
   * resolves. Reject with a `SettingsSaveError` to show the server's message, with an error that has `status: 403` to show the
   * "not allowed" banner, or with anything else for "Your changes were not saved. Try again." in the bar.
   */
  onSave?: (patch: SettingsPayfastPatch) => Promise<void> | void;
  onUndo?: () => void;
  /** "Test a R5 payment". One at a time: while the promise is pending the button shows its loading ring. */
  onTestPayment?: () => Promise<void> | void;
  /** "Reconnect": starts connecting PayFast again. One at a time, like the test payment. */
  onReconnect?: () => Promise<void> | void;
};

/** The saved settings, as the person edits them. Nothing live (the last message, the connection) belongs here. */
type Draft = { card: boolean; debitOrder: boolean };

const toDraft = (vm: SettingsPayfastVm): Draft => ({
  card: vm.cardEnabled,
  debitOrder: vm.debitOrderEnabled,
});

function patchOf(from: Draft, to: Draft): SettingsPayfastPatch {
  const patch: SettingsPayfastPatch = {};
  if (to.card !== from.card) patch["payfast.card_enabled"] = to.card;
  if (to.debitOrder !== from.debitOrder)
    patch["payfast.debit_order_enabled"] = to.debitOrder;
  return patch;
}

const ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-10)",
};
// The board draws the word "On" as plain text. It is also the click target of the switch beside it.
const WORD: CSSProperties = { cursor: "pointer" };

/** How long ago PayFast last sent a message, in words. */
function agoText(seconds: number | null): string {
  if (seconds === null) return t("settingsPayfast.lastMessage.none");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 1) return t("settingsPayfast.lastMessage.now");
  if (minutes < 60)
    return t(
      minutes === 1
        ? "settingsPayfast.lastMessage.minute"
        : "settingsPayfast.lastMessage.minutes",
      { count: minutes },
    );
  const hours = Math.floor(minutes / 60);
  if (hours < 24)
    return t(
      hours === 1
        ? "settingsPayfast.lastMessage.hour"
        : "settingsPayfast.lastMessage.hours",
      { count: hours },
    );
  const days = Math.floor(hours / 24);
  return t(
    days === 1
      ? "settingsPayfast.lastMessage.day"
      : "settingsPayfast.lastMessage.days",
    { count: days },
  );
}

/**
 * On or Off, as the board draws it (plain bold text). The word is the label of a real switch that is hidden from the eye but
 * not from the keyboard or a screen reader, so a click on the word, Space on the switch and a screen reader's toggle all do the
 * same thing.
 */
function MethodSwitch({
  label,
  on,
  onChange,
}: {
  label: string;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <>
      <label htmlFor={id} style={WORD}>
        {on ? t("settingsPayfast.on") : t("settingsPayfast.off")}
      </label>
      <VisuallyHidden>
        <Switch
          surface="admin"
          id={id}
          label={label}
          checked={on}
          onChange={onChange}
        />
      </VisuallyHidden>
    </>
  );
}

/** Settings, Payment provider. */
export function SettingsPayfastScreen({
  vm,
  onSave,
  onUndo,
  onTestPayment,
  onReconnect,
}: SettingsPayfastScreenProps) {
  const ids = useId();
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft);
  const [forbidden, setForbidden] = useState(false);
  const test = useGuardedAction(onTestPayment, "Test a R5 payment");
  const reconnect = useGuardedAction(onReconnect, "Reconnect");
  // The rows are words, so there is no field for a server message to sit under: the bar says it.
  const serverMessage = Object.values(failure?.fields ?? {})[0];
  const unplaced = failure !== undefined && !forbidden;
  const change = (update: (d: Draft) => Draft, clears: readonly string[]) => {
    setForbidden(false);
    edit(update, clears);
  };
  const rules = vm.paymentFailure;

  return (
    <SettingsLayout
      active="payfast"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsPayfast.title")}
      after={
        <>
          {forbidden ? (
            <Notice surface="admin" tone="danger">
              {t("settingsPayfast.forbidden")}
            </Notice>
          ) : null}
          {visible ? (
            <UnsavedBar
              saving={saving}
              failed={unplaced}
              failedText={serverMessage}
              onUndo={() => {
                setForbidden(false);
                undo();
                onUndo?.();
              }}
              onSave={() => {
                const patch = patchOf(base, draft);
                setForbidden(false);
                void save(async () => {
                  if (Object.keys(patch).length === 0) return;
                  try {
                    await onSave?.(patch);
                  } catch (error) {
                    setForbidden(isForbiddenError(error));
                    throw error;
                  }
                });
              }}
            />
          ) : null}
        </>
      }
    >
      {test.failed ? (
        <Notice surface="admin" tone="danger">
          {t("settingsPayfast.testFailed")}
        </Notice>
      ) : null}
      {reconnect.failed ? (
        <Notice surface="admin" tone="danger">
          {t("settingsPayfast.reconnectFailed")}
        </Notice>
      ) : null}
      <Card
        title={t("settingsPayfast.card.title")}
        action={<StatusBadge status={vm.connection} />}
      >
        <FactRows
          rows={[
            {
              id: "merchant",
              label: t("settingsPayfast.merchant.label"),
              value: t("settingsPayfast.merchant.value", {
                last4: vm.merchantLast4,
              }),
            },
            {
              id: "reference",
              label: t("settingsPayfast.reference.label"),
              value: t("settingsPayfast.reference.value"),
            },
            {
              id: "card",
              label: t("settingsPayfast.methods.card"),
              value: (
                <MethodSwitch
                  label={t("settingsPayfast.methods.cardLabel")}
                  on={draft.card}
                  onChange={(card) =>
                    change((d) => ({ ...d, card }), ["payfast.card_enabled"])
                  }
                />
              ),
            },
            {
              id: "debit",
              label: t("settingsPayfast.methods.debitOrder"),
              value: (
                <MethodSwitch
                  label={t("settingsPayfast.methods.debitOrderLabel")}
                  on={draft.debitOrder}
                  onChange={(debitOrder) =>
                    change(
                      (d) => ({ ...d, debitOrder }),
                      ["payfast.debit_order_enabled"],
                    )
                  }
                />
              ),
            },
            {
              id: "payout",
              label: t("settingsPayfast.payout"),
              value: vm.payoutTiming,
            },
            {
              id: "last",
              label: t("settingsPayfast.lastMessage.label"),
              value: agoText(vm.lastMessageAgoSeconds),
            },
          ]}
        />
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            loading={test.pending}
            onClick={() => test.run()}
          >
            {t("settingsPayfast.test")}
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            loading={reconnect.pending}
            onClick={() => reconnect.run()}
          >
            {t("settingsPayfast.reconnect")}
          </Button>
        </div>
      </Card>
      <Card title={t("settingsPayfast.failure.title")}>
        <div>
          <SettingRow label={t("settingsPayfast.failure.retry")}>
            <WithUnit unit={t("settingsPayfast.failure.days")}>
              <NumberField
                readOnly
                inputMode="text"
                ariaLabel={t("settingsPayfast.failure.retryLabel")}
                value={rules.retryAfterDays.join(", ")}
                onChange={() => {}}
              />
            </WithUnit>
          </SettingRow>
          <SettingRow label={t("settingsPayfast.failure.pause")}>
            <WithUnit unit={t("settingsPayfast.failure.days")}>
              <NumberField
                readOnly
                ariaLabel={t("settingsPayfast.failure.pauseLabel")}
                value={String(rules.pauseWebsiteAfterDays)}
                onChange={() => {}}
              />
            </WithUnit>
          </SettingRow>
          <SettingRow label={t("settingsPayfast.failure.takeDown")}>
            <WithUnit unit={t("settingsPayfast.failure.days")}>
              <NumberField
                readOnly
                ariaLabel={t("settingsPayfast.failure.takeDownLabel")}
                value={String(rules.takeWebsiteDownAfterDays)}
                onChange={() => {}}
              />
            </WithUnit>
          </SettingRow>
          <SettingRow
            labelId={`${ids}-tell`}
            label={t("settingsPayfast.failure.tell")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-tell`}
              checked={rules.tellClient}
              readOnly
              onChange={() => {}}
            />
          </SettingRow>
        </div>
      </Card>
    </SettingsLayout>
  );
}
