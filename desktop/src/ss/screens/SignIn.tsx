import { t } from "@signal-story/i18n";
import {
  Brand,
  Button,
  Card,
  PageTitle,
  TextField,
  TextLink,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useState } from "react";
import type { SignInVm } from "./SignIn.vm.ts";

// admin/SignIn, SignInSent and SignInExpired: a centred card on the page colour. The page layout and the "while waiting"
// box (no library component matches: Panel outlined is 14 16 with radius 12, Card section 20 with radius 16, the board
// draws 16 with radius 14) are built from tokens and literal layout sizes; everything else is a library component.
// Scanned by tools/pixel/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.
const PAGE: CSSProperties = {
  position: "relative",
  flex: 1,
  boxSizing: "border-box",
  minHeight: 720,
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "var(--ss-space-40)",
  padding: "var(--ss-space-32)",
  background: "var(--ss-color-page)",
};
const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  boxSizing: "border-box",
  minHeight: 720,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const CARD: CSSProperties = {
  maxWidth: 400,
  width: "100%",
  display: "flex",
  flexDirection: "column",
};
// Text has no library component yet, so it takes the type tokens. The board's 15 over 22 paragraph is the phone
// body-sm role (the only token with those numbers); the note is the admin meta role; "while waiting" the eyebrow role.
const BODY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
const NOTE: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const EYEBROW: CSSProperties = {
  color: "var(--ss-color-muted)",
  fontSize: "var(--ss-type-eyebrow-size)",
  fontWeight: "var(--ss-type-eyebrow-weight)",
  letterSpacing: "var(--ss-type-eyebrow-tracking)",
  textTransform:
    "var(--ss-type-eyebrow-transform)" as CSSProperties["textTransform"],
};

// The email form board draws its page box without border-box (so it is 64px taller than the sent and expired boards).
// The board is the truth, so `plain` keeps that.
function Page({
  children,
  aside,
  plain = false,
}: {
  children: ReactNode;
  aside?: ReactNode;
  plain?: boolean;
}) {
  return (
    <div style={plain ? { ...ROOT, boxSizing: "content-box" } : ROOT}>
      <main style={plain ? { ...PAGE, boxSizing: "content-box" } : PAGE}>
        <div style={CARD}>
          <Card variant="auth">{children}</Card>
        </div>
        {aside}
      </main>
    </div>
  );
}

function Heading({ children }: { children: ReactNode }) {
  return <PageTitle surface="admin">{children}</PageTitle>;
}

function EmailForm({ vm }: { vm: SignInVm }) {
  const [email, setEmail] = useState(vm.email);
  return (
    <Page plain>
      <Brand />
      <Heading>{t("signIn.title")}</Heading>
      <TextField
        label={t("signIn.email.label")}
        placeholder={t("signIn.email.placeholder")}
        type="email"
        autoComplete="email"
        value={email}
        onChange={setEmail}
        error={vm.error}
      />
      <Button size="admin-40" loading={vm.state === "sending"} type="submit">
        {t("signIn.send")}
      </Button>
      <span style={NOTE}>{t("signIn.adminsOnly")}</span>
    </Page>
  );
}

function Sent({ vm }: { vm: SignInVm }) {
  const waiting =
    vm.resendInSeconds === undefined ? undefined : (
      <div
        style={{
          position: "absolute",
          left: "calc(50% + 240px)",
          top: "50%",
          marginTop: -40,
          display: "flex",
          flexDirection: "column",
          gap: "var(--ss-space-10)",
        }}
      >
        <span style={EYEBROW}>{t("signIn.sent.waiting")}</span>
        <div
          style={{
            boxSizing: "border-box",
            padding: "var(--ss-space-16)",
            borderRadius: "var(--ss-radius-14)",
            background: "var(--ss-color-surface)",
            border: "var(--ss-border-hairline)",
          }}
        >
          <Button size="admin-34" variant="secondary" disabled>
            {t("signIn.sent.againIn", { seconds: vm.resendInSeconds })}
          </Button>
        </div>
      </div>
    );
  return (
    <Page aside={waiting}>
      <Brand />
      <Heading>{t("signIn.sent.title")}</Heading>
      <p style={BODY}>
        {t("signIn.sent.bodyStart")} <b>{vm.email}</b>.{" "}
        {t("signIn.sent.bodyEnd")}
      </p>
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: "var(--ss-space-16)",
        }}
      >
        <Button size="admin-34" variant="secondary" href="#again">
          {t("signIn.sent.again")}
        </Button>
        <TextLink href="#other">{t("signIn.sent.differentEmail")}</TextLink>
      </div>
    </Page>
  );
}

function Expired() {
  return (
    <Page>
      <Brand />
      <Heading>{t("signIn.expired.title")}</Heading>
      <p style={BODY}>{t("signIn.expired.body")}</p>
      <div style={{ display: "flex" }}>
        <Button size="admin-40" href="#new">
          {t("signIn.expired.action")}
        </Button>
      </div>
    </Page>
  );
}

/** The admin sign-in card for each state of the view model. */
export function SignInScreen({ vm }: { vm: SignInVm }) {
  if (vm.state === "sent") return <Sent vm={vm} />;
  if (vm.state === "expired") return <Expired />;
  return <EmailForm vm={vm} />;
}
