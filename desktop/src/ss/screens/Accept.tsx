import { t } from "@signal-story/i18n";
import {
  Avatar,
  Brand,
  Button,
  Card,
  FactRows,
  PageTitle,
  TextField,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import {
  type AcceptDraft,
  type AcceptVm,
  canJoin,
  initialsOf,
} from "./Accept.vm.ts";
import type { InviteRole } from "./InviteAdmin.vm.ts";
import { useSyncedState } from "./useSyncedState.ts";

// admin/Accept and AcceptExpired: a centred card on the page colour, like SignIn. The form card is 440 wide and the
// expired card 400, as the boards draw them. Everything on the card is a library component; the page layout is built
// from tokens and literal layout sizes.
const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: 760,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const PAGE: CSSProperties = {
  flex: 1,
  minHeight: 760,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  background: "var(--ss-color-page)",
  padding: "var(--ss-space-32)",
};
const CARD: CSSProperties = {
  width: "100%",
  maxWidth: 440,
  display: "flex",
  flexDirection: "column",
};
const PHOTO: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-16)",
};
const PHOTO_TEXT: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const FIELDS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-14)",
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const BODY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

const ROLE_LABEL: Record<InviteRole, string> = {
  everything: "inviteAdmin.role.everything",
  run_the_day: "inviteAdmin.role.runTheDay",
  see_money: "inviteAdmin.role.seeMoney",
};

// The form board draws its page box without border-box (so it is 64px taller than the expired board, which is 720 in
// all). The board is the truth, so `plain` keeps that.
function Page({
  children,
  plain = false,
}: {
  children: ReactNode;
  plain?: boolean;
}) {
  const box = plain
    ? undefined
    : ({ boxSizing: "border-box", minHeight: 720 } as const);
  return (
    <div style={{ ...ROOT, ...box }}>
      <main style={{ ...PAGE, ...box }}>
        <div style={{ ...CARD, ...(plain ? undefined : { maxWidth: 400 }) }}>
          <Card variant="auth">{children}</Card>
        </div>
      </main>
    </div>
  );
}

export type AcceptScreenProps = {
  vm: AcceptVm;
  /** "Join Signal Story" was pressed with a name. */
  onSubmit?: (draft: AcceptDraft) => void;
  /** "Upload a photo" was pressed. */
  onUploadPhoto?: () => void;
};

function Form({ vm, onSubmit, onUploadPhoto }: AcceptScreenProps) {
  const [name, setName] = useSyncedState(vm.name);
  const [cell, setCell] = useSyncedState(vm.cell);
  const draft: AcceptDraft = { name, cell };
  const ready = canJoin(draft);
  return (
    <Page plain>
      <Brand />
      <PageTitle surface="admin">
        {t("accept.title", { name: vm.inviterName })}
      </PageTitle>
      <div style={PHOTO}>
        <Avatar initials={initialsOf(name)} size={72} tone="peach" />
        <div style={PHOTO_TEXT}>
          <span style={LABEL}>{t("accept.photo")}</span>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onUploadPhoto?.()}
          >
            {t("accept.upload")}
          </Button>
        </div>
      </div>
      <div style={FIELDS}>
        <TextField label={t("accept.name")} value={name} onChange={setName} />
        <TextField
          label={t("accept.cell")}
          placeholder={t("accept.cellPlaceholder")}
          value={cell}
          onChange={setCell}
          error={vm.error}
        />
      </div>
      <FactRows
        rows={[
          {
            id: "role",
            label: t("accept.youCan"),
            value: t(ROLE_LABEL[vm.role]),
          },
          {
            id: "signIn",
            label: t("accept.signingIn"),
            value: t("accept.signingInValue"),
          },
        ]}
      />
      <Button
        size="admin-40"
        disabled={!ready}
        onClick={() => {
          if (ready) onSubmit?.(draft);
        }}
      >
        {t("accept.join")}
      </Button>
    </Page>
  );
}

function Expired({ vm }: AcceptScreenProps) {
  return (
    <Page>
      <Brand />
      <PageTitle surface="admin">{t("accept.expired.title")}</PageTitle>
      <p style={BODY}>{t("accept.expired.body", { name: vm.inviterName })}</p>
    </Page>
  );
}

/** The accept card for each state of the view model. "Join Signal Story" stays disabled until there is a name. */
export function AcceptScreen(props: AcceptScreenProps) {
  return props.vm.state === "expired" ? (
    <Expired {...props} />
  ) : (
    <Form {...props} />
  );
}
