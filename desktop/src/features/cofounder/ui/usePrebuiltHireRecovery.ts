import * as React from "react";

import type { CompanyAccessData } from "@/features/cofounder/accessHooks";
import { fetchCompanyJobHireIntents } from "@/features/cofounder/jobAssignments";
import type { ManagedAgent } from "@/shared/api/types";

import type { CompanyHireHeadRecord } from "../../company-hiring/companyHireModels";
import { fetchCurrentCompanyHireHead } from "../../company-hiring/hireRelay";
import type { FunctionId } from "../cofounderRecords";
import { sameProposal } from "./prebuiltHireDialogHelpers";
import type { PrebuiltAgent } from "../prebuiltAgents";
import { findRecoverablePrebuiltHire } from "../prebuiltHireRecovery";
import {
  readPrebuiltHireChoice,
  readPrebuiltHireProgress,
  writePrebuiltHireChoice,
  writePrebuiltHireProgress,
} from "../prebuiltHireStorage";
import type {
  PrebuiltHireChoice,
  PrebuiltHireProgress,
} from "../prebuiltHireStorage";

export type ChoiceDraft = {
  runtimeId: string;
  providerId: string;
  modelId: string;
  effortLevel: string;
};

type HireRecoveryState =
  | "idle"
  | "checking"
  | "ready"
  | "employee_removed"
  | "failed";

type StateSetter<T> = React.Dispatch<React.SetStateAction<T>>;

type RecoveryQuery<T> = {
  data: T | undefined;
  isError: boolean;
  isPending: boolean;
};

type PrebuiltHireRecoveryArgs = {
  accessQuery: RecoveryQuery<CompanyAccessData>;
  agent: PrebuiltAgent | null;
  communityId: string | null;
  defaultChannelId: string | null | undefined;
  emptyChoice: ChoiceDraft;
  functionId: FunctionId | null;
  headQuery: RecoveryQuery<CompanyHireHeadRecord | null>;
  isJobHire: boolean;
  jobId: string | null;
  managedAgentsQuery: RecoveryQuery<ManagedAgent[]>;
  onChoiceChange: StateSetter<ChoiceDraft>;
  onChannelChange: StateSetter<string>;
  onFailureChange: StateSetter<string | null>;
  onHasSavedChoiceChange: StateSetter<boolean>;
  onProgressChange: StateSetter<PrebuiltHireProgress | null>;
  onRecoveryStateChange: StateSetter<HireRecoveryState>;
  open: boolean;
  progress: PrebuiltHireProgress | null;
  recoveryState: HireRecoveryState;
  submitting: boolean;
};

export function usePrebuiltHireRecovery({
  accessQuery,
  agent,
  communityId,
  defaultChannelId,
  emptyChoice,
  functionId,
  headQuery,
  isJobHire,
  jobId,
  managedAgentsQuery,
  onChoiceChange,
  onChannelChange,
  onFailureChange,
  onHasSavedChoiceChange,
  onProgressChange,
  onRecoveryStateChange,
  open,
  progress,
  recoveryState,
  submitting,
}: PrebuiltHireRecoveryArgs) {
  React.useEffect(() => {
    if (!open || !communityId || !functionId) return;
    const savedProgress = readPrebuiltHireProgress(
      communityId,
      functionId,
      jobId,
    );
    const savedChoice = readPrebuiltHireChoice(communityId) ?? null;
    const preferredChoice = savedProgress?.choice ?? savedChoice;
    onProgressChange(savedProgress);
    // Saved browser state is only a recovery hint. Keep the action disabled
    // until its current relay head and local employee state are checked.
    onRecoveryStateChange("checking");
    onHasSavedChoiceChange(savedChoice !== null);
    onChoiceChange(
      preferredChoice
        ? {
            runtimeId: preferredChoice.runtimeId,
            providerId: preferredChoice.providerId,
            modelId: preferredChoice.modelId,
            effortLevel: preferredChoice.effortLevel ?? "",
          }
        : emptyChoice,
    );
    onChannelChange(
      savedProgress?.introductionChannelId ?? defaultChannelId ?? "",
    );
    onFailureChange(null);
  }, [
    communityId,
    defaultChannelId,
    emptyChoice,
    functionId,
    jobId,
    onChannelChange,
    onChoiceChange,
    onFailureChange,
    onHasSavedChoiceChange,
    onProgressChange,
    onRecoveryStateChange,
    open,
  ]);

  React.useEffect(() => {
    if (
      !open ||
      !communityId ||
      !functionId ||
      !agent ||
      progress ||
      recoveryState !== "checking"
    ) {
      return;
    }
    if ((!isJobHire && accessQuery.isPending) || managedAgentsQuery.isPending) {
      return;
    }
    if ((!isJobHire && accessQuery.isError) || managedAgentsQuery.isError) {
      onRecoveryStateChange("failed");
      onFailureChange(
        "Signal Story could not check for an unfinished hire, so it will not start another one. Close this and try again.",
      );
      return;
    }
    let cancelled = false;
    const recover = async () => {
      try {
        let recoveredHead: CompanyHireHeadRecord | null = null;
        if (isJobHire && jobId) {
          const intents = await fetchCompanyJobHireIntents();
          for (const intent of intents) {
            if (intent.functionId !== functionId || intent.jobId !== jobId) {
              continue;
            }
            const candidate = await fetchCurrentCompanyHireHead(intent.hireId);
            if (
              sameProposal(candidate, intent.hireId, agent) &&
              candidate?.head.status !== "denied" &&
              candidate?.head.status !== "hired"
            ) {
              recoveredHead = candidate;
              break;
            }
          }
        } else {
          const recovered = await findRecoverablePrebuiltHire(
            accessQuery.data?.slotHires ?? [],
            functionId,
            fetchCurrentCompanyHireHead,
          );
          recoveredHead = recovered?.head ?? null;
        }
        if (cancelled) return;
        if (!recoveredHead) {
          onRecoveryStateChange("ready");
          return;
        }
        const proposal = recoveredHead.head.proposal;
        if (!proposal.modelId) {
          onRecoveryStateChange("failed");
          onFailureChange(
            "This unfinished hire has no model selected. Choose a model before hiring. Signal Story will not create another agent without one.",
          );
          return;
        }
        const savedChoice = readPrebuiltHireChoice(communityId);
        const preservedEffort =
          savedChoice?.runtimeId === proposal.runtimeId &&
          savedChoice.providerId === (proposal.providerId ?? "") &&
          savedChoice.modelId === proposal.modelId
            ? savedChoice.effortLevel
            : undefined;
        const recoveredChoice: PrebuiltHireChoice = {
          runtimeId: proposal.runtimeId,
          providerId: proposal.providerId ?? "",
          modelId: proposal.modelId,
          ...(preservedEffort ? { effortLevel: preservedEffort } : {}),
        };
        const recoveredProgress: PrebuiltHireProgress = {
          hireId: proposal.hireId,
          functionId,
          ...(jobId ? { jobId } : {}),
          agentId: agent.id,
          introductionChannelId: proposal.introductionChannelId,
          choice: recoveredChoice,
          ...(recoveredHead.head.employeePubkey
            ? { employeePubkey: recoveredHead.head.employeePubkey }
            : {}),
        };
        writePrebuiltHireChoice(communityId, recoveredChoice);
        writePrebuiltHireProgress(communityId, recoveredProgress);
        onChoiceChange({
          ...recoveredChoice,
          effortLevel: recoveredChoice.effortLevel ?? "",
        });
        onChannelChange(proposal.introductionChannelId);
        onHasSavedChoiceChange(true);
        onProgressChange(recoveredProgress);
        const attachedEmployee = recoveredHead.head.employeePubkey;
        const hasLocalEmployee = Boolean(
          attachedEmployee &&
            managedAgentsQuery.data?.some(
              (candidate) =>
                candidate.pubkey.toLowerCase() ===
                attachedEmployee.toLowerCase(),
            ),
        );
        onRecoveryStateChange(
          recoveredHead.head.status === "approved" &&
            attachedEmployee &&
            !hasLocalEmployee
            ? "employee_removed"
            : "ready",
        );
      } catch {
        if (cancelled) return;
        onRecoveryStateChange("failed");
        onFailureChange(
          "Signal Story found an unfinished hire but could not read it, so it will not start another one. Close this and try again.",
        );
      }
    };
    void recover();
    return () => {
      cancelled = true;
    };
  }, [
    accessQuery.data?.slotHires,
    accessQuery.isError,
    accessQuery.isPending,
    agent,
    communityId,
    functionId,
    isJobHire,
    jobId,
    managedAgentsQuery.data,
    managedAgentsQuery.isError,
    managedAgentsQuery.isPending,
    onChoiceChange,
    onFailureChange,
    onHasSavedChoiceChange,
    onChannelChange,
    onProgressChange,
    onRecoveryStateChange,
    open,
    progress,
    recoveryState,
  ]);

  React.useEffect(() => {
    if (!open || !progress || submitting) return;
    if (headQuery.isPending || managedAgentsQuery.isPending) return;
    if (headQuery.isError) {
      if (recoveryState === "checking") {
        onRecoveryStateChange("failed");
        onFailureChange(
          "Signal Story found an unfinished hire but could not read it, so it will not start another one. Close this and try again.",
        );
      }
      return;
    }
    if (!headQuery.data) {
      // A previous window can stop after writing its local progress but before
      // its first relay create. That is still resumable, including the
      // Operations persona-only interruption.
      if (recoveryState === "checking") onRecoveryStateChange("ready");
      return;
    }
    if (managedAgentsQuery.isError) {
      onRecoveryStateChange("failed");
      onFailureChange(
        "Signal Story could not check this employee on this Mac. Close this and try again.",
      );
      return;
    }
    const attachedEmployee = headQuery.data.head.employeePubkey;
    const hasLocalEmployee = Boolean(
      attachedEmployee &&
        managedAgentsQuery.data?.some(
          (candidate) =>
            candidate.pubkey.toLowerCase() === attachedEmployee.toLowerCase(),
        ),
    );
    if (
      headQuery.data.head.status === "approved" &&
      attachedEmployee &&
      !hasLocalEmployee
    ) {
      onRecoveryStateChange("employee_removed");
    } else if (
      recoveryState === "checking" ||
      recoveryState === "employee_removed"
    ) {
      onRecoveryStateChange("ready");
    }
  }, [
    headQuery.data,
    headQuery.isError,
    headQuery.isPending,
    managedAgentsQuery.data,
    managedAgentsQuery.isError,
    managedAgentsQuery.isPending,
    onFailureChange,
    onRecoveryStateChange,
    open,
    progress,
    recoveryState,
    submitting,
  ]);
}
