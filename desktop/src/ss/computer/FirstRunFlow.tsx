import { useEffect, useRef, useSyncExternalStore } from "react";
import { FirstRunScreen } from "../screens/FirstRun.tsx";
import {
  createFirstRunController,
  type FirstRunControllerOptions,
  type FirstRunDone,
} from "./firstRun.ts";

export type FirstRunFlowProps = FirstRunControllerOptions;

/**
 * The first run: the pure `FirstRunScreen` driven by the controller. `onDone` runs once, when step 5 has finished
 * (the agents run here, or this computer stands by); the app then goes to Home. Leaving before that stops the
 * heartbeat the first run started.
 */
export function FirstRunFlow(props: FirstRunFlowProps) {
  // One controller for the life of the flow; the props it was made with are read once.
  const handedOver = useRef(false);
  const ref = useRef<ReturnType<typeof createFirstRunController> | undefined>(
    undefined,
  );
  if (ref.current === undefined) {
    ref.current = createFirstRunController({
      ...props,
      onDone: (done: FirstRunDone) => {
        handedOver.current = true;
        props.onDone(done);
      },
    });
  }
  const controller = ref.current;
  const vm = useSyncExternalStore(
    controller.subscribe,
    controller.getViewModel,
    controller.getViewModel,
  );
  useEffect(() => () => controller.dispose(handedOver.current), [controller]);
  return (
    <FirstRunScreen
      vm={vm}
      onContinue={(next) => void controller.onContinue(next)}
      onChooseFolder={() => void controller.onChooseFolder()}
      onCheckAgain={() => controller.onCheckAgain()}
    />
  );
}
