import type { FunctionId } from "./cofounderRecords";

export type PrebuiltHireChoice = {
  runtimeId: string;
  providerId: string;
  modelId: string;
  effortLevel?: string;
};

export type PrebuiltHireProgress = {
  hireId: string;
  functionId: FunctionId;
  /** Present only for a specialist. Head hires retain the S1 function-only key. */
  jobId?: string;
  agentId: string;
  introductionChannelId: string;
  choice: PrebuiltHireChoice;
  employeePubkey?: string;
  introductionEventId?: string;
  directChannelId?: string;
  firstMessageEventId?: string;
};

/**
 * The short-lived map state that lets the owner reopen the direct chat after
 * a successful first message. It is deliberately scoped to one community and
 * one part, just like an unfinished hire recovery record.
 */
export type PrebuiltHireCompletion = {
  hireId: string;
  functionId: FunctionId;
  /** Present only for a specialist. Head hires retain the S1 function-only key. */
  jobId?: string;
  agentId: string;
  employeePubkey: string;
  directChannelId: string;
  firstMessageEventId: string;
  firstMessage: string;
};

/**
 * Durable local status for the detached host start that follows a completed
 * hire. It is scoped by community and function in storage, never by relay.
 */
export type PrebuiltHireStartup = {
  agentId: string;
  employeePubkey: string;
  error?: string;
  functionId: FunctionId;
  hireId: string;
  jobId?: string;
  status: "starting" | "failed";
};

const CHOICE_KEY_PREFIX = "company-map-prebuilt-choice:v1:";
const PROGRESS_KEY_PREFIX = "company-map-prebuilt-progress:v1:";
const COMPLETION_KEY_PREFIX = "company-map-prebuilt-completion:v1:";
const STARTUP_KEY_PREFIX = "company-map-prebuilt-startup:v1:";
const FUNCTION_IDS = new Set<FunctionId>([
  "sales",
  "operations",
  "customer_success",
  "finance",
  "brand",
]);

function storage(): Storage | null {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

function choiceKey(communityId: string) {
  return `${CHOICE_KEY_PREFIX}${communityId}`;
}

function scopedFunctionKey(functionId: FunctionId, jobId?: string | null) {
  return jobId ? `${functionId}:${jobId}` : functionId;
}

function progressKey(
  communityId: string,
  functionId: FunctionId,
  jobId?: string | null,
) {
  return `${PROGRESS_KEY_PREFIX}${communityId}:${scopedFunctionKey(functionId, jobId)}`;
}

function completionKey(
  communityId: string,
  functionId: FunctionId,
  jobId?: string | null,
) {
  return `${COMPLETION_KEY_PREFIX}${communityId}:${scopedFunctionKey(functionId, jobId)}`;
}

function startupKey(
  communityId: string,
  functionId: FunctionId,
  jobId?: string | null,
) {
  return `${STARTUP_KEY_PREFIX}${communityId}:${scopedFunctionKey(functionId, jobId)}`;
}

function nonEmptyString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

function parseChoice(value: unknown): PrebuiltHireChoice | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return null;
  }
  const record = value as Record<string, unknown>;
  if (
    Object.keys(record).some(
      (key) =>
        key !== "runtimeId" &&
        key !== "providerId" &&
        key !== "modelId" &&
        key !== "effortLevel",
    ) ||
    !nonEmptyString(record.runtimeId) ||
    typeof record.providerId !== "string" ||
    !nonEmptyString(record.modelId) ||
    (record.effortLevel !== undefined && !nonEmptyString(record.effortLevel))
  ) {
    return null;
  }
  return {
    runtimeId: record.runtimeId.trim(),
    providerId: record.providerId.trim(),
    modelId: record.modelId.trim(),
    ...(typeof record.effortLevel === "string"
      ? { effortLevel: record.effortLevel.trim() }
      : {}),
  };
}

function readJson(key: string): unknown {
  const target = storage();
  if (!target) return null;
  try {
    const raw = target.getItem(key);
    return raw ? (JSON.parse(raw) as unknown) : null;
  } catch {
    return null;
  }
}

function writeJson(key: string, value: unknown) {
  const target = storage();
  if (!target) return false;
  try {
    target.setItem(key, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

export function readPrebuiltHireChoice(
  communityId: string | null | undefined,
): PrebuiltHireChoice | null {
  if (!communityId) return null;
  return parseChoice(readJson(choiceKey(communityId)));
}

export function writePrebuiltHireChoice(
  communityId: string | null | undefined,
  choice: PrebuiltHireChoice,
) {
  if (!communityId || !parseChoice(choice)) return false;
  return writeJson(choiceKey(communityId), choice);
}

export function readPrebuiltHireProgress(
  communityId: string | null | undefined,
  functionId: FunctionId,
  jobId?: string | null,
): PrebuiltHireProgress | null {
  if (!communityId) return null;
  const raw = readJson(progressKey(communityId, functionId, jobId));
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    return null;
  }
  const record = raw as Record<string, unknown>;
  const choice = parseChoice(record.choice);
  if (
    Object.keys(record).some(
      (key) =>
        key !== "hireId" &&
        key !== "functionId" &&
        key !== "jobId" &&
        key !== "agentId" &&
        key !== "introductionChannelId" &&
        key !== "choice" &&
        key !== "employeePubkey" &&
        key !== "introductionEventId" &&
        key !== "directChannelId" &&
        key !== "firstMessageEventId" &&
        key !== "firstMoveEventId",
    ) ||
    !nonEmptyString(record.hireId) ||
    record.functionId !== functionId ||
    (jobId ? record.jobId !== jobId : record.jobId !== undefined) ||
    !FUNCTION_IDS.has(record.functionId as FunctionId) ||
    !nonEmptyString(record.agentId) ||
    !nonEmptyString(record.introductionChannelId) ||
    !choice ||
    (record.employeePubkey !== undefined &&
      !nonEmptyString(record.employeePubkey)) ||
    (record.introductionEventId !== undefined &&
      !nonEmptyString(record.introductionEventId)) ||
    (record.directChannelId !== undefined &&
      !nonEmptyString(record.directChannelId)) ||
    (record.firstMessageEventId !== undefined &&
      !nonEmptyString(record.firstMessageEventId)) ||
    (record.firstMoveEventId !== undefined &&
      !nonEmptyString(record.firstMoveEventId)) ||
    (record.firstMessageEventId !== undefined &&
      record.firstMoveEventId !== undefined)
  ) {
    return null;
  }
  return {
    hireId: record.hireId.trim(),
    functionId,
    ...(jobId ? { jobId } : {}),
    agentId: record.agentId.trim(),
    introductionChannelId: record.introductionChannelId.trim(),
    choice,
    ...(typeof record.employeePubkey === "string"
      ? { employeePubkey: record.employeePubkey.trim() }
      : {}),
    ...(typeof record.introductionEventId === "string"
      ? { introductionEventId: record.introductionEventId.trim() }
      : {}),
    ...(typeof record.directChannelId === "string"
      ? { directChannelId: record.directChannelId.trim() }
      : {}),
    ...(typeof record.firstMessageEventId === "string"
      ? { firstMessageEventId: record.firstMessageEventId.trim() }
      : typeof record.firstMoveEventId === "string"
        ? { firstMessageEventId: record.firstMoveEventId.trim() }
        : {}),
  };
}

export function writePrebuiltHireProgress(
  communityId: string | null | undefined,
  progress: PrebuiltHireProgress,
) {
  if (!communityId || !readableProgress(progress)) return false;
  return writeJson(
    progressKey(communityId, progress.functionId, progress.jobId),
    progress,
  );
}

function readableProgress(value: PrebuiltHireProgress): boolean {
  return (
    nonEmptyString(value.hireId) &&
    FUNCTION_IDS.has(value.functionId) &&
    (value.jobId === undefined || nonEmptyString(value.jobId)) &&
    (value.jobId === undefined || nonEmptyString(value.jobId)) &&
    nonEmptyString(value.agentId) &&
    nonEmptyString(value.introductionChannelId) &&
    parseChoice(value.choice) !== null &&
    (value.employeePubkey === undefined ||
      nonEmptyString(value.employeePubkey)) &&
    (value.introductionEventId === undefined ||
      nonEmptyString(value.introductionEventId)) &&
    (value.directChannelId === undefined ||
      nonEmptyString(value.directChannelId)) &&
    (value.firstMessageEventId === undefined ||
      nonEmptyString(value.firstMessageEventId))
  );
}

function readableCompletion(value: PrebuiltHireCompletion): boolean {
  return (
    nonEmptyString(value.hireId) &&
    FUNCTION_IDS.has(value.functionId) &&
    (value.jobId === undefined || nonEmptyString(value.jobId)) &&
    nonEmptyString(value.agentId) &&
    nonEmptyString(value.employeePubkey) &&
    nonEmptyString(value.directChannelId) &&
    nonEmptyString(value.firstMessageEventId) &&
    nonEmptyString(value.firstMessage)
  );
}

function readableStartup(value: PrebuiltHireStartup): boolean {
  return (
    nonEmptyString(value.hireId) &&
    FUNCTION_IDS.has(value.functionId) &&
    nonEmptyString(value.agentId) &&
    nonEmptyString(value.employeePubkey) &&
    (value.status === "starting" || value.status === "failed") &&
    (value.status !== "failed" || nonEmptyString(value.error)) &&
    (value.status !== "starting" || value.error === undefined)
  );
}

export function readPrebuiltHireCompletion(
  communityId: string | null | undefined,
  functionId: FunctionId,
  jobId?: string | null,
): PrebuiltHireCompletion | null {
  if (!communityId) return null;
  const raw = readJson(completionKey(communityId, functionId, jobId));
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    return null;
  }
  const record = raw as Record<string, unknown>;
  if (
    Object.keys(record).some(
      (key) =>
        key !== "hireId" &&
        key !== "functionId" &&
        key !== "jobId" &&
        key !== "agentId" &&
        key !== "employeePubkey" &&
        key !== "directChannelId" &&
        key !== "firstMessageEventId" &&
        key !== "firstMessage",
    ) ||
    record.functionId !== functionId ||
    (jobId ? record.jobId !== jobId : record.jobId !== undefined) ||
    !FUNCTION_IDS.has(record.functionId as FunctionId) ||
    !nonEmptyString(record.hireId) ||
    !nonEmptyString(record.agentId) ||
    !nonEmptyString(record.employeePubkey) ||
    !nonEmptyString(record.directChannelId) ||
    !nonEmptyString(record.firstMessageEventId) ||
    !nonEmptyString(record.firstMessage)
  ) {
    return null;
  }
  return {
    hireId: record.hireId.trim(),
    functionId,
    ...(jobId ? { jobId } : {}),
    agentId: record.agentId.trim(),
    employeePubkey: record.employeePubkey.trim(),
    directChannelId: record.directChannelId.trim(),
    firstMessageEventId: record.firstMessageEventId.trim(),
    firstMessage: record.firstMessage.trim(),
  };
}

export function writePrebuiltHireCompletion(
  communityId: string | null | undefined,
  completion: PrebuiltHireCompletion,
) {
  if (!communityId || !readableCompletion(completion)) return false;
  return writeJson(
    completionKey(communityId, completion.functionId, completion.jobId),
    completion,
  );
}

/** Reads one scoped detached-start status, rejecting malformed local data. */
export function readPrebuiltHireStartup(
  communityId: string | null | undefined,
  functionId: FunctionId,
  jobId?: string | null,
): PrebuiltHireStartup | null {
  if (!communityId) return null;
  const raw = readJson(startupKey(communityId, functionId, jobId));
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
    return null;
  }
  const record = raw as Record<string, unknown>;
  const status = record.status;
  if (
    Object.keys(record).some(
      (key) =>
        key !== "hireId" &&
        key !== "functionId" &&
        key !== "jobId" &&
        key !== "agentId" &&
        key !== "employeePubkey" &&
        key !== "status" &&
        key !== "error",
    ) ||
    record.functionId !== functionId ||
    (jobId ? record.jobId !== jobId : record.jobId !== undefined) ||
    !FUNCTION_IDS.has(record.functionId as FunctionId) ||
    !nonEmptyString(record.hireId) ||
    !nonEmptyString(record.agentId) ||
    !nonEmptyString(record.employeePubkey) ||
    (status !== "starting" && status !== "failed") ||
    (status === "failed" && !nonEmptyString(record.error)) ||
    (status === "starting" && record.error !== undefined)
  ) {
    return null;
  }
  return {
    hireId: record.hireId.trim(),
    functionId,
    ...(jobId ? { jobId } : {}),
    agentId: record.agentId.trim(),
    employeePubkey: record.employeePubkey.trim(),
    status,
    ...(typeof record.error === "string" ? { error: record.error.trim() } : {}),
  };
}

/** Persists a valid detached-start status for the map recovery affordance. */
export function writePrebuiltHireStartup(
  communityId: string | null | undefined,
  startup: PrebuiltHireStartup,
) {
  if (!communityId || !readableStartup(startup)) return false;
  return writeJson(
    startupKey(communityId, startup.functionId, startup.jobId),
    startup,
  );
}

/** Removes a stale detached-start status after a successful host start. */
export function clearPrebuiltHireStartup(
  communityId: string | null | undefined,
  functionId: FunctionId,
  jobId?: string | null,
) {
  if (!communityId) return;
  try {
    storage()?.removeItem(startupKey(communityId, functionId, jobId));
  } catch {
    // The hire is complete even when a stale startup notice cannot be cleared.
  }
}

export function clearPrebuiltHireProgress(
  communityId: string | null | undefined,
  functionId: FunctionId,
  jobId?: string | null,
) {
  if (!communityId) return;
  try {
    storage()?.removeItem(progressKey(communityId, functionId, jobId));
  } catch {
    // Local recovery is optional. A storage failure must not hide the hire UI.
  }
}
