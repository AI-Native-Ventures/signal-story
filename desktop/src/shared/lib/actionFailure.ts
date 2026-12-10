/** A safe, compact diagnosis for a user action that did not complete. */
export type ActionFailure = {
  action: string;
  stage: string;
  failureClass: "signing" | "connection" | "server" | "unknown";
  title: string;
  message: string;
  details: string;
  status: number | null;
  code: string | null;
  /** Safe YYYY-MM-DD date supplied by a known monthly-limit response. */
  resetDate: string | null;
};

type ActionFailureInput = {
  action: string;
  stage: string;
  error: unknown;
  status?: number | null;
  code?: string | null;
};

const SAFE_VALUE = /^[a-z0-9][a-z0-9_.-]{0,79}$/iu;

function safeValue(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const normalized = value.trim().toLowerCase();
  return SAFE_VALUE.test(normalized) ? normalized : null;
}

function safeCode(value: unknown): string | null {
  const code = safeValue(value);
  if (!code) return null;
  // A native or provider exception can attach arbitrary structured fields.
  // Treat credential-shaped values as untrusted even when they happen to fit
  // the compact machine-code grammar.
  return /nsec|secret|token|password|credential|bearer/iu.test(code)
    ? null
    : code;
}

function structuredValue(error: unknown, name: string): unknown {
  if (typeof error !== "object" || error === null) return undefined;
  return (error as Record<string, unknown>)[name];
}

function statusValue(value: unknown): number | null {
  return typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 100 &&
    value <= 599
    ? value
    : null;
}

function resetDateValue(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const match = /^(\d{4}-\d{2}-\d{2})(?:T[^\s]+)?$/u.exec(value.trim());
  if (!match) return null;
  const date = new Date(`${match[1]}T00:00:00.000Z`);
  return Number.isNaN(date.valueOf()) ||
    date.toISOString().slice(0, 10) !== match[1]
    ? null
    : match[1];
}

function failureDetails(input: {
  action: string;
  stage: string;
  failureClass: ActionFailure["failureClass"];
  status: number | null;
  code: string | null;
  resetDate: string | null;
}): string {
  const details = [
    `action=${input.action}`,
    `stage=${input.stage}`,
    `class=${input.failureClass}`,
    `status=${input.status ?? "none"}`,
    `code=${input.code ?? "none"}`,
  ];
  if (input.resetDate) {
    details.push(`reset_date=${input.resetDate}`);
  }
  return details.join("\n");
}

function errorMessage(error: unknown): string {
  return error instanceof Error
    ? error.message
    : typeof error === "string"
      ? error
      : "";
}

function knownFailure(error: unknown): ActionFailure | null {
  if (error instanceof ActionFailureError) return error.actionFailure;
  if (typeof error !== "object" || error === null) return null;
  const candidate = (error as { actionFailure?: unknown }).actionFailure;
  return isActionFailure(candidate) ? candidate : null;
}

function isActionFailure(value: unknown): value is ActionFailure {
  if (typeof value !== "object" || value === null) return false;
  const failure = value as Partial<ActionFailure>;
  const action = safeValue(failure.action);
  const stage = safeValue(failure.stage);
  const failureClass = failure.failureClass;
  if (
    !action ||
    !stage ||
    (failureClass !== "signing" &&
      failureClass !== "connection" &&
      failureClass !== "server" &&
      failureClass !== "unknown")
  ) {
    return false;
  }
  const status = statusValue(failure.status);
  if (failure.status !== status) return false;
  const code = failure.code === null ? null : safeCode(failure.code);
  if (failure.code !== code) return false;
  const resetDate =
    failure.resetDate === null ? null : resetDateValue(failure.resetDate);
  if (failure.resetDate !== resetDate) return false;
  const copy = description({ action, failureClass, status, code, resetDate });
  const details = failureDetails({
    action,
    stage,
    failureClass,
    status,
    code,
    resetDate,
  });
  return (
    failure.title === copy.title &&
    failure.message === copy.message &&
    failure.details === details
  );
}

function failureCode(
  failureClass: ActionFailure["failureClass"],
  message: string,
  suppliedCode: string | null,
): string | null {
  if (suppliedCode) return suppliedCode;
  if (failureClass === "signing") {
    if (/keyring|locked/iu.test(message)) return "identity_keyring_locked";
    if (/recovery|lost|identity/iu.test(message)) return "identity_recovery";
    return "signing_unavailable";
  }
  if (failureClass === "connection" && /timeout|timed out/iu.test(message)) {
    return "request_timeout";
  }
  if (failureClass === "connection") return "connection_unavailable";
  return null;
}

function description(input: {
  action: string;
  failureClass: ActionFailure["failureClass"];
  status: number | null;
  code: string | null;
  resetDate: string | null;
}): Pick<ActionFailure, "title" | "message"> {
  if (input.action === "prospect-search") {
    if (input.code === "discovery_not_configured") {
      return {
        title: "Prospect search is not set up",
        message:
          "Prospect search is not set up on this server yet. The server owner needs to add the Outscraper key.",
      };
    }
    if (input.code === "tenant_community_unknown") {
      return {
        title: "Business could not be confirmed",
        message:
          "Signal Story could not confirm which business this is. Check your connection and try again.",
      };
    }
    if (input.code === "sales_channel_not_allowed") {
      return {
        title: "Sales channel not set up",
        message:
          "The private Sales channel is not set up yet. An owner or admin of this business sets it up by opening Leads once. Ask one of them, then retry.",
      };
    }
    if (input.code === "monthly_limit") {
      return {
        title: "Monthly prospect search limit reached",
        message: input.resetDate
          ? `You have used this month’s prospect searches. They reset on ${input.resetDate}.`
          : "You have used this month’s prospect searches. They reset at the start of next month.",
      };
    }
    if (input.code === "relay_membership_required") {
      return {
        title: "Community access required",
        message: "Join this community to search for prospects.",
      };
    }
    if (input.code === "discovery_unsupported") {
      return {
        title: "Prospect search is unavailable",
        message:
          "This server does not support prospect search yet. The server owner needs to update it.",
      };
    }
    if (input.code === "discovery_provider_auth") {
      return {
        title: "Prospect search provider needs attention",
        message:
          "The prospect search provider rejected the server key. The server owner should check the Outscraper key.",
      };
    }
    if (input.code === "discovery_provider_credits") {
      return {
        title: "Prospect search provider has no credits",
        message:
          "The prospect search provider has no credits left. The server owner needs to top up Outscraper.",
      };
    }
    if (input.code === "discovery_provider_busy") {
      return {
        title: "Prospect search provider is busy",
        message: "The prospect search provider is busy. Try again in a minute.",
      };
    }
    if (input.code === "discovery_provider_unavailable") {
      return {
        title: "Prospect search is temporarily unavailable",
        message: "The prospect search provider did not answer. Try again.",
      };
    }
    if (input.code === "discovery_usage_unavailable") {
      return {
        title: "Prospect search usage is unavailable",
        message:
          "Prospect search could not check this month’s usage. Try again.",
      };
    }
  }
  const label = input.action.replaceAll("-", " ");
  if (input.failureClass === "signing") {
    return {
      title: "Signing failed",
      message: `Signal Story could not sign the ${label}. Restore or unlock your identity, then relaunch.`,
    };
  }
  if (input.failureClass === "connection") {
    return {
      title: "Connection failed",
      message: `Signal Story could not reach the relay for the ${label}. Check your connection and retry.`,
    };
  }
  if (input.failureClass === "server") {
    const status =
      input.status === null ? "an unknown status" : `HTTP ${input.status}`;
    const code = input.code ? `, code ${input.code}` : "";
    return {
      title: "Server request failed",
      message: `The relay returned ${status}${code} for the ${label}.`,
    };
  }
  return {
    title: "Action failed",
    message: `Signal Story could not complete the ${label}. Retry after checking the details.`,
  };
}

/**
 * Maps an arbitrary thrown value to a display-safe and log-safe diagnosis.
 * Raw thrown text is used only to determine the class and is never copied into
 * the returned message or details, because native failures can contain private
 * path or credential context.
 */
export function actionFailureFromError(
  input: ActionFailureInput,
): ActionFailure {
  const previous = knownFailure(input.error);
  if (previous) return previous;

  const message = errorMessage(input.error);
  const status =
    statusValue(input.status) ??
    statusValue(structuredValue(input.error, "status"));
  const suppliedCode =
    safeCode(input.code) ?? safeCode(structuredValue(input.error, "code"));
  const resetDate =
    resetDateValue(structuredValue(input.error, "resetsAt")) ??
    resetDateValue(structuredValue(input.error, "resets_at"));
  const signing =
    input.stage.includes("sign") ||
    /identity.*(?:recovery|lost|locked)|event signing|keyring|\bnsec\b/iu.test(
      message,
    );
  const connection =
    suppliedCode === "network" ||
    suppliedCode?.includes("timeout") ||
    /network|connect(?:ion)?|offline|timeout|timed out|socket|relay unavailable/iu.test(
      message,
    );
  const failureClass: ActionFailure["failureClass"] = signing
    ? "signing"
    : status !== null
      ? "server"
      : connection
        ? "connection"
        : "unknown";
  const code = failureCode(failureClass, message, suppliedCode);
  const action = safeValue(input.action) ?? "unknown-action";
  const stage = safeValue(input.stage) ?? "unknown-stage";
  const copy = description({ action, failureClass, status, code, resetDate });
  const details = failureDetails({
    action,
    stage,
    failureClass,
    status,
    code,
    resetDate,
  });
  return {
    action,
    stage,
    failureClass,
    status,
    code,
    resetDate,
    details,
    ...copy,
  };
}

/** Wraps a safe action failure so callers cannot accidentally discard it. */
export class ActionFailureError extends Error {
  readonly actionFailure: ActionFailure;

  constructor(actionFailure: ActionFailure) {
    super(actionFailure.message);
    this.name = "ActionFailureError";
    this.actionFailure = actionFailure;
  }
}

/** Writes only structured, non-secret diagnostics to the desktop renderer log. */
export function logActionFailure(failure: ActionFailure): void {
  console.warn(
    `[colony-action-failure] ${failure.details.replaceAll("\n", " ")}`,
  );
}
