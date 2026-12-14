import type { ChatLeadVm } from "./ChatLead.vm.ts";
import { ChatScreen, type ChatScreenProps } from "./ChatScreen.tsx";

export type ChatLeadScreenProps = Omit<ChatScreenProps, "flavour" | "vm"> & {
  vm: ChatLeadVm;
};

/** entrepreneur/ChatLead: the chat before she pays, with "Send the link to start" and "Ask for photos". */
export function ChatLeadScreen({ vm, ...rest }: ChatLeadScreenProps) {
  return <ChatScreen flavour="lead" vm={vm} {...rest} />;
}
