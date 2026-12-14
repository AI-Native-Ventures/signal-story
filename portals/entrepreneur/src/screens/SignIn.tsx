import { t } from "@signal-story/i18n";
import {
  Button,
  Notice,
  PhoneField,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { EntryTitle } from "./EntryTitle.tsx";
import {
  type SignInVm,
  canSendCode,
  digitCount,
  MIN_DIGITS,
  numberTyped,
  typeCell,
} from "./SignIn.vm.ts";

export type SignInScreenProps = {
  vm: SignInVm;
  /** Called with the next view model on every keystroke. The screen shows only what the view model says. */
  onChange?: (next: SignInVm) => void;
  /**
   * "Send my code" calls this with the number as typed. The owner asks the server for a code and, when it answers,
   * opens the code page showing that number. Never called under 9 digits or while a request is on its way.
   */
  onSubmit?: (cell: string) => void;
};

/** entrepreneur/SignIn: sign in with a code sent to your WhatsApp. */
export function SignInScreen({ vm, onChange, onSubmit }: SignInScreenProps) {
  return (
    <PhoneShell
      topBar={<PhoneTopBar />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            disabled={digitCount(vm.cell) < MIN_DIGITS}
            loading={vm.sending}
            onClick={() => {
              if (canSendCode(vm)) onSubmit?.(numberTyped(vm));
            }}
          >
            {t("entrepreneur.sign-in.send")}
          </Button>
        </StickyFooter>
      }
    >
      <EntryTitle
        gap={8}
        title={t("entrepreneur.sign-in.title")}
        lede={t("entrepreneur.sign-in.lede")}
      />
      {vm.problem === null ? null : (
        <Notice surface="phone" tone="danger">
          {t(`entrepreneur.sign-in.problem.${vm.problem}`)}
        </Notice>
      )}
      <PhoneField
        label={t("entrepreneur.sign-in.cell")}
        type="tel"
        value={vm.cell}
        autoComplete="tel"
        onChange={(value) => onChange?.(typeCell(vm, value))}
      />
    </PhoneShell>
  );
}
