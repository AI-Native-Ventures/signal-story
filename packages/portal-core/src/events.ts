// Server-sent events for a portal page: useEvents(path, onEvent, onResync).
//
// An EventSource that reconnects on its own schedule: after a failure it waits 1s, then 2s, 4s, 8s, 16s and 30s, and stays
// at 30s. A connection that opened resets the wait to 1s. There is no replay: events sent while the page was offline are
// gone, so on every open that follows a failure the hook calls onResync() and the page refetches what it shows.

/** The wait before reconnect number `attempt` (0 is the first): 1000, 2000, 4000, 8000, 16000, then 30000 ms. */
export function backoffDelay(attempt: number): number {
  return Math.min(1000 * 2 ** attempt, 30_000);
}

/** The part of EventSource this module uses, so a test can pass a fake. */
export type EventSourceLike = {
  onopen: ((event: unknown) => void) | null;
  onerror: ((event: unknown) => void) | null;
  onmessage: ((event: MessageEvent<string>) => void) | null;
  close(): void;
};

export type ConnectOptions = {
  /** Every default ("message") event, with its raw data. Parse it yourself. */
  onEvent: (event: MessageEvent<string>) => void;
  /** After a reconnect has opened: refetch. Never called for a first connection that opened at once. */
  onResync?: () => void;
  /** Tests only. Defaults to the browser's EventSource. */
  EventSourceImpl?: new (url: string) => EventSourceLike;
};

/** Open the stream and keep it open. Returns the function that closes it for good (and cancels a pending reconnect). */
export function connectEvents(path: string, { onEvent, onResync, EventSourceImpl }: ConnectOptions): () => void {
  const Source = EventSourceImpl ?? (EventSource as unknown as new (url: string) => EventSourceLike);
  let stopped = false;
  let attempt = 0;
  let afterFailure = false;
  let current: EventSourceLike | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const open = () => {
    timer = undefined;
    const source = new Source(path);
    current = source;
    source.onopen = () => {
      if (stopped || current !== source) return;
      attempt = 0;
      if (afterFailure) {
        afterFailure = false;
        onResync?.();
      }
    };
    source.onmessage = (event) => {
      if (stopped || current !== source) return;
      onEvent(event);
    };
    source.onerror = () => {
      if (stopped || current !== source) return;
      // Close it ourselves: the browser's own retry has no cap and no resync.
      source.close();
      current = null;
      afterFailure = true;
      timer = setTimeout(open, backoffDelay(attempt));
      attempt += 1;
    };
  };

  open();
  return () => {
    stopped = true;
    if (timer !== undefined) clearTimeout(timer);
    current?.close();
    current = null;
  };
}
