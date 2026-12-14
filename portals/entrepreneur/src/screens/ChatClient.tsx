import type { ChatClientVm } from "./ChatClient.vm.ts";
import { ChatScreen, type ChatScreenProps } from "./ChatScreen.tsx";

export type ChatClientScreenProps = Omit<ChatScreenProps, "flavour" | "vm"> & {
  vm: ChatClientVm;
};

/** entrepreneur/ChatClient: the chat with a client looked after, with "Pass to Signal Story" and "Offer her more". */
export function ChatClientScreen({ vm, ...rest }: ChatClientScreenProps) {
  return <ChatScreen flavour="client" vm={vm} {...rest} />;
}
