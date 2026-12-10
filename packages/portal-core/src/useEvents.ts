import { useEffect, useRef } from "react";
import { connectEvents } from "./events.ts";

/**
 * Listen to a server-sent event stream for as long as the component is mounted. It reconnects with a growing wait
 * (see events.ts) and calls `onResync` after every reconnect, so the page refetches what it shows (there is no replay).
 * The newest `onEvent` and `onResync` are always the ones called; changing them does not reconnect. Only `path` does.
 */
export function useEvents(path: string, onEvent: (event: MessageEvent<string>) => void, onResync?: () => void): void {
  const handlers = useRef({ onEvent, onResync });
  handlers.current = { onEvent, onResync };
  useEffect(
    () =>
      connectEvents(path, {
        onEvent: (event) => handlers.current.onEvent(event),
        onResync: () => handlers.current.onResync?.(),
      }),
    [path],
  );
}
