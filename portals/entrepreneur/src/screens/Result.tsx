import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  Notice,
  PageTitle,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TopBarActions,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useRef, useState } from "react";
import { SUBTITLE } from "./callStyles.ts";
import {
  RESULT_CHOICES,
  type ResultChoice,
  type ResultPayload,
  type ResultVm,
  payloadFor,
} from "./Result.vm.ts";

const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-4)",
};
const CHOICES: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};

export type ResultScreenProps = {
  vm: ResultVm;
  /**
   * Save was tapped with a valid form. `call_back` has no time yet: the caller goes on to the call back page and posts
   * from there; every other result is posted as it is.
   */
  onSave?: (payload: ResultPayload) => Promise<void> | void;
  /** The post is out: Save shows its ring and ignores taps. */
  saving?: boolean;
  /** The last save did not work: the screen says so and the form keeps what was typed. */
  failed?: boolean;
  /** Every link to another page (back, alerts, account) calls this with its address on a click. Without it they are plain links. */
  onNavigate?: (href: string, event: MouseEvent<HTMLElement>) => void;
  /** The help icon: open the help sheet for this screen. Without it the icon is a link to `?help`. */
  onHelp?: (event: MouseEvent<HTMLElement>) => void;
};

type Form = { start: string; choice: ResultChoice | null; note: string };

/** The form's own state, started from the view model and started over when the call or the starting point changes. */
function useForm(vm: ResultVm) {
  const start = `${vm.callId}|${vm.selected ?? ""}|${vm.note}`;
  const [form, setForm] = useState<Form>({
    start,
    choice: vm.selected,
    note: vm.note,
  });
  let current = form;
  if (form.start !== start) {
    // A different call (or a different starting point): start over from it, never keep what was typed for the last one.
    current = { start, choice: vm.selected, note: vm.note };
    setForm(current);
  }
  return {
    choice: current.choice,
    note: current.note,
    setChoice: (choice: ResultChoice) => setForm((f) => ({ ...f, choice })),
    setNote: (note: string) => setForm((f) => ({ ...f, note })),
  };
}

/** entrepreneur/Result: five ways a call can end, a note for a change request, and Save. */
export function ResultScreen({
  vm,
  onSave,
  saving = false,
  failed = false,
  onNavigate,
  onHelp,
}: ResultScreenProps) {
  const go = (href: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);
  const { choice, note, setChoice, setNote } = useForm(vm);
  const payload = payloadFor(choice, note);
  // The saving flag arrives at the next render, so a second tap in the same batch would still see Save open. The ref
  // closes it at once; a render with saving off (the post failed, or it never started) opens it again.
  const saveOut = useRef(false);
  if (!saving) saveOut.current = false;
  const save = async () => {
    if (saveOut.current || saving || payload === null) return;
    saveOut.current = true;
    try {
      await onSave?.(payload);
    } catch {
      saveOut.current = false;
    }
  };
  const detail = (id: ResultChoice) =>
    id === "no_answer"
      ? t("entrepreneur.result.detail.no_answer", {
          used: vm.triesUsed,
          of: vm.triesOf,
        })
      : t(`entrepreneur.result.detail.${id}`);
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={go(vm.backHref)}
          wordmark={false}
          end={
            <TopBarActions
              helpHref="?help"
              alertsHref="/alerts"
              accountHref="/me"
              unread={vm.unread}
              initials={vm.initials}
              onHelp={onHelp}
              onAlerts={go("/alerts")}
              onAccount={go("/me")}
            />
          }
        />
      }
      footer={
        <StickyFooter>
          {failed ? (
            <Notice tone="danger" surface="phone">
              {t("entrepreneur.result.failed")}
            </Notice>
          ) : null}
          <Button
            size="phone-56"
            variant="primary"
            disabled={payload === null}
            loading={saving}
            onClick={() => void save()}
          >
            {t("entrepreneur.result.save")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={HEAD}>
        <PageTitle surface="phone">{t("entrepreneur.result.title")}</PageTitle>
        <p style={SUBTITLE}>{vm.business}</p>
      </div>
      <div style={CHOICES}>
        {RESULT_CHOICES.map((id) => (
          <ChoiceCard
            key={id}
            selected={choice === id}
            onChange={() => setChoice(id)}
          >
            <ChoiceCardText
              title={t(`entrepreneur.result.choice.${id}`)}
              detail={detail(id)}
            />
          </ChoiceCard>
        ))}
      </div>
      {choice === "wants_change" ? (
        <PhoneField
          label={t("entrepreneur.result.noteLabel")}
          value={note}
          onChange={setNote}
        />
      ) : null}
    </PhoneShell>
  );
}
