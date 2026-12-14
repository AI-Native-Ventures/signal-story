import { t } from "@signal-story/i18n";
import {
  Button,
  Card,
  HairlineRow,
  TextField,
  isPlainLeftClick,
} from "@signal-story/ui";
import { type CSSProperties, type FormEvent, useState } from "react";
import { ConnColumns, ConnDetailFrame } from "./ConnDetail.tsx";
import type { ConnTile } from "./ConnDetail.vm.ts";
import {
  type ConnKeyConfig,
  type ConnKeyInput,
  type ConnKeyKind,
  type ConnKeyVm,
  parseSpendCap,
} from "./ConnKey.vm.ts";

// Settings, Connections, Outscraper and Logo.dev: the connect page of an account that needs one key and nothing else. No
// board draws these two pages (ruling R9): they reuse the Cloudflare page's layout (the shared ConnDetailFrame: trail,
// title with its badge, the open button, a row of figures, then two columns of cards) and are checked by component tree
// (ConnKey.test.mjs), not by pixels. The key is typed here and goes out through `onConnect`; it is never drawn back.
// Scanned by tools/pixel/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type ConnKeyScreenProps = {
  vm: ConnKeyVm;
  /**
   * Save was pressed. `secret` is the trimmed key typed in this sitting and `config` the settings that were touched; a part
   * that was not touched is absent. The screen clears the key field when the promise resolves. A rejection keeps what was
   * typed and shows the error's message under the field.
   */
  onConnect?: (input: ConnKeyInput) => void | Promise<void>;
  /** "Open on ..." was clicked: the parent opens the account's dashboard in the browser. */
  onOpenExternal?: (url: string) => void;
};

/** Where each account's own dashboard is. */
export const KEY_DASHBOARD_URL: Record<ConnKeyKind, string> = {
  outscraper: "https://app.outscraper.com",
  logo_dev: "https://www.logo.dev/dashboard",
};

const FORM: CSSProperties = { margin: 0, minWidth: 0 };
const BODY: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-14)",
};
const HELP: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const ACTIONS: CSSProperties = { display: "flex", gap: "var(--ss-space-10)" };
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const VALUE: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  color: "var(--ss-color-muted)",
};

/** Every time on the page is a Johannesburg time. */
const checkedFormat = new Intl.DateTimeFormat("en-GB", {
  timeZone: "Africa/Johannesburg",
  day: "numeric",
  month: "short",
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});

function checkedText(iso: string | undefined): string {
  if (!iso) return t("admin.conn-key.tiles.lastCheckNever");
  const at = new Date(iso);
  if (Number.isNaN(at.getTime()))
    return t("admin.conn-key.tiles.lastCheckNever");
  return checkedFormat.format(at);
}

function tilesOf(vm: ConnKeyVm): ConnTile[] {
  return [
    {
      id: "lastCheck",
      label: t("admin.conn-key.tiles.lastCheck"),
      value: checkedText(vm.lastCheckedAt),
    },
    {
      id: "last4",
      label: t("admin.conn-key.tiles.last4"),
      value: vm.last4 ?? t("admin.conn-key.tiles.last4None"),
    },
  ];
}

/** The connect page of a key-only account. */
export function ConnKeyScreen({
  vm,
  onConnect,
  onOpenExternal,
}: ConnKeyScreenProps) {
  const hasCap = vm.kind === "outscraper";
  // What is typed in this sitting. Neither field is ever filled from the view model: a saved key is not drawn back.
  const [secret, setSecret] = useState("");
  const [cap, setCap] = useState("");
  const [capTouched, setCapTouched] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<string | undefined>();
  const [capError, setCapError] = useState<string | undefined>();
  const saved = vm.status !== "not_connected";
  const typedKey = secret.trim();
  const ready = typedKey !== "" || (hasCap && capTouched);
  const dashboard = KEY_DASHBOARD_URL[vm.kind];

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving) return;
    setFailure(undefined);
    setCapError(undefined);
    const input: { secret?: string; config?: ConnKeyConfig } = {};
    if (typedKey !== "") input.secret = typedKey;
    if (hasCap && capTouched) {
      const parsed = parseSpendCap(cap);
      if (parsed === undefined) {
        setCapError(t("admin.conn-key.limits.capInvalid"));
        return;
      }
      input.config = { daily_spend_cap: parsed };
    }
    if (input.secret === undefined && input.config === undefined) {
      if (!saved) setFailure(t("admin.conn-key.key.empty"));
      return;
    }
    setSaving(true);
    try {
      await onConnect?.(input);
      setSecret("");
      setCap("");
      setCapTouched(false);
    } catch (error) {
      setFailure(
        error instanceof Error && error.message !== ""
          ? error.message
          : t("admin.conn-key.key.failed"),
      );
    } finally {
      setSaving(false);
    }
  }

  return (
    <ConnDetailFrame
      needsCount={vm.needsCount}
      title={t(`admin.conn-key.title.${vm.kind}`)}
      status={vm.status}
      errorCode={vm.errorCode}
      actions={
        <Button
          size="admin-34"
          variant="secondary"
          href={dashboard}
          onClick={(event) => {
            if (onOpenExternal && isPlainLeftClick(event)) {
              event.preventDefault();
              onOpenExternal(dashboard);
            }
          }}
        >
          {t(`admin.conn-key.open.${vm.kind}`)}
        </Button>
      }
      tiles={tilesOf(vm)}
    >
      <form style={FORM} onSubmit={submit} noValidate>
        <ConnColumns
          leftFlex="3 1 520px"
          rightFlex="2 1 320px"
          left={
            <Card title={t("admin.conn-key.key.title")}>
              <div style={BODY}>
                <TextField
                  label={t("admin.conn-key.key.field")}
                  type="password"
                  name="key"
                  autoComplete="off"
                  value={secret}
                  onChange={setSecret}
                  error={failure}
                />
                <p style={HELP}>{t("admin.conn-key.key.help")}</p>
                <div style={ACTIONS}>
                  <Button
                    size="admin-40"
                    type="submit"
                    loading={saving}
                    disabled={!ready}
                  >
                    {saved
                      ? t("admin.conn-key.key.replace")
                      : t("admin.conn-key.key.connect")}
                  </Button>
                </div>
              </div>
            </Card>
          }
          right={
            <>
              <Card title={t("admin.conn-key.usedBy.title")}>
                <HairlineRow surface="admin" ruled={false}>
                  <span style={LABEL}>
                    {t(`admin.conn-key.usedFor.${vm.kind}`)}
                  </span>
                  <span style={VALUE}>{t("admin.conn-key.usedBy.scout")}</span>
                </HairlineRow>
              </Card>
              <Card title={t("admin.conn-key.limits.title")}>
                {hasCap ? (
                  <div style={BODY}>
                    <TextField
                      label={t("admin.conn-key.limits.dailyCap")}
                      name="dailySpendCap"
                      autoComplete="off"
                      placeholder={
                        vm.dailySpendCap === undefined
                          ? undefined
                          : String(vm.dailySpendCap)
                      }
                      value={cap}
                      onChange={(value) => {
                        setCap(value);
                        setCapTouched(true);
                        setCapError(undefined);
                      }}
                      error={capError}
                    />
                    <p style={HELP}>{t("admin.conn-key.limits.capHelp")}</p>
                  </div>
                ) : (
                  <HairlineRow surface="admin" ruled={false}>
                    <span style={LABEL}>{t("admin.conn-key.limits.none")}</span>
                  </HairlineRow>
                )}
              </Card>
            </>
          }
        />
      </form>
    </ConnDetailFrame>
  );
}
