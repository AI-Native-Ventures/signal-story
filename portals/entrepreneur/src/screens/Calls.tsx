import type { CallsVm } from "./Calls.vm.ts";
import { CallRows } from "./CallRow.tsx";
import { CallsFrame, type OpenLink } from "./CallsFrame.tsx";

export type CallsScreenProps = {
  vm: CallsVm;
  /** A row, a tab or any link was pressed. The router passes its own navigation here. */
  onOpen?: OpenLink;
};

/** entrepreneur/Calls: the businesses waiting for a first call, longest waiting first, as the server ordered them. */
export function CallsScreen({ vm, onOpen }: CallsScreenProps) {
  return (
    <CallsFrame chrome={vm.chrome} tab="to_call" onOpen={onOpen}>
      <CallRows rows={vm.rows} onOpen={onOpen} />
    </CallsFrame>
  );
}
