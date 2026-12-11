import { useCallback } from "react";
import {
  type ComputerServices,
  useComputerServices,
} from "../computer/ComputerServices.tsx";
import { FirstRunFlow } from "../computer/FirstRunFlow.tsx";
import type { FirstRunDone } from "../computer/firstRun.ts";
import { isCanary } from "../shell/channel.ts";
import { ServicesWaiting } from "../shell/ServicesWaiting.tsx";
import { SsShell } from "../shell/SsShell.tsx";

/** Nothing to navigate to from the first run: the nav is not drawn, and the first run ends by asking the gate again. */
const NO_NAVIGATION = () => {};

export type FirstRunGateProps = {
  /** What the first run needs (the signed relay calls, the native host, who is signed in). `undefined` until the app has built it. */
  services: ComputerServices | undefined;
  /** The first run ended (the computer row exists) or the relay says this computer is signed out: ask who this computer is again. */
  onFinished: () => void;
  /** Where the running heartbeat goes once the first run has started it. */
  onDone?: (done: FirstRunDone) => void;
};

function Pane({
  onFinished,
  onDone,
}: Pick<FirstRunGateProps, "onFinished" | "onDone">) {
  const services = useComputerServices();
  if (!services) return <ServicesWaiting />;
  return (
    <FirstRunFlow
      api={services.api}
      host={services.host}
      signedInAs={services.signedInAs}
      onDone={(done) => {
        onDone?.(done);
        onFinished();
      }}
      onSignedOut={onFinished}
    />
  );
}

/**
 * Where the sign-in gate sends a signed-in computer that has no computer row: the real five-step "Set up this computer"
 * (P1-T14's FirstRunFlow), inside the app shell's providers, drawn before the app and its router exist. When the last step
 * has made the row, the gate is asked again and lets the app through.
 */
export function FirstRunGate({
  services,
  onFinished,
  onDone,
}: FirstRunGateProps) {
  const finished = useCallback(() => onFinished(), [onFinished]);
  return (
    <SsShell canary={isCanary()} onNavigate={NO_NAVIGATION} services={services}>
      <Pane onFinished={finished} onDone={onDone} />
    </SsShell>
  );
}
