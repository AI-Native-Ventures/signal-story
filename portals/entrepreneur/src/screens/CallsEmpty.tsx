import { t } from "@signal-story/i18n";
import { Button, EmptyState } from "@signal-story/ui";
import type { CallsEmptyVm } from "./CallsEmpty.vm.ts";
import { CallsFrame, type OpenLink } from "./CallsFrame.tsx";

export type CallsEmptyScreenProps = {
  vm: CallsEmptyVm;
  onOpen?: OpenLink;
};

/** entrepreneur/CallsEmpty: nobody waiting. Says when calls usually land and offers a way to bring in a business. */
export function CallsEmptyScreen({ vm, onOpen }: CallsEmptyScreenProps) {
  return (
    <CallsFrame chrome={vm.chrome} tab="to_call" onOpen={onOpen}>
      <EmptyState
        icon="phone"
        title={t("entrepreneur.calls-empty.title")}
        description={t("entrepreneur.calls-empty.description")}
        action={
          <Button
            size="phone-56"
            variant="primary"
            href={vm.bringInHref}
            onClick={(event) => onOpen?.(vm.bringInHref, event)}
          >
            {t("entrepreneur.calls-empty.bringIn")}
          </Button>
        }
      />
    </CallsFrame>
  );
}
