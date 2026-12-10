import {
  FREE_LIMIT_CODE,
  FREE_LIMIT_COPY,
  isFreeLimitText,
} from "@/features/agents/lib/friendlyAgentLastError";

/** A connection-test failure that keeps the native result's machine code. */
export class OnboardingConnectionError extends Error {
  code?: string;
  constructor(message: string, code?: string) {
    super(message);
    this.name = "OnboardingConnectionError";
    this.code = code;
  }
}

/**
 * What Connect shows for a failed proof turn. A temporary free-route refusal
 * gets one plain sentence, whether the native test coded it or only quoted it.
 */
export function onboardingFailureCopy(error: Error): string {
  const coded =
    error instanceof OnboardingConnectionError &&
    error.code === FREE_LIMIT_CODE;
  return coded || isFreeLimitText(error.message)
    ? FREE_LIMIT_COPY
    : error.message;
}
