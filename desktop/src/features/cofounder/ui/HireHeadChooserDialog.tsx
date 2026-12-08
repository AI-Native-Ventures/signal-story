import { useEffect, useState } from "react";

import { Button } from "@/shared/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/shared/ui/dialog";

import type { TeamMember } from "@/features/company-team/teamModels";
import type { FunctionId, FunctionSlotView } from "../cofounderRecords";
import { FUNCTION_DETAILS, FUNCTION_ORDER } from "../functions";
import { prebuiltJobId, PREBUILT_SPECIALISTS } from "../prebuiltAgents";
import type { PrebuiltAgent } from "../prebuiltAgents";
import type { CompanyJobHead } from "../jobAssignments";
import {
  companyJobAssigneeIsOnActiveTeam,
  ownAgentJobsForMap,
} from "../ownAgentJobs";
import { hireChooserStepForSlot } from "../hireChooserModel";

/** What a part of the company says about itself in the chooser. */
export function hireChoiceNote(slot: FunctionSlotView | undefined): string {
  if (slot?.state === "filled") return "Has a head";
  if (slot?.state === "covered_by_scout") return "Scout covers it for now";
  return "No head yet";
}

function memberName(member: TeamMember | undefined): string {
  return (
    member?.managedAgent?.name?.trim() ||
    member?.fallbackName?.trim() ||
    "Agent"
  );
}

export function HireHeadChooserDialog({
  canHire,
  companyJobHeads,
  members,
  onChooseHead,
  onChooseSpecialist,
  onChooseOwnAgent,
  onOpenChange,
  open,
  slots,
}: {
  canHire: boolean;
  companyJobHeads: readonly CompanyJobHead[];
  members: readonly TeamMember[];
  onChooseHead: (functionId: FunctionId) => void;
  onChooseSpecialist: (
    functionId: FunctionId,
    agent: PrebuiltAgent,
    jobId: string,
  ) => void;
  onChooseOwnAgent: (functionId: FunctionId) => void;
  onOpenChange: (open: boolean) => void;
  open: boolean;
  slots: readonly FunctionSlotView[];
}) {
  const [selectedDepartment, setSelectedDepartment] =
    useState<FunctionId | null>(null);
  useEffect(() => {
    if (!open) setSelectedDepartment(null);
  }, [open]);

  const slotFor = (functionId: FunctionId) =>
    slots.find((slot) => slot.functionId === functionId);
  const departmentName = selectedDepartment
    ? FUNCTION_DETAILS[selectedDepartment].name
    : "";

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent className="max-w-md" data-testid="hire-chooser-dialog">
        <DialogHeader>
          {selectedDepartment ? (
            <Button
              className="w-fit px-0"
              data-testid="hire-chooser-back"
              onClick={() => setSelectedDepartment(null)}
              type="button"
              variant="ghost"
            >
              Back
            </Button>
          ) : null}
          <DialogTitle>Hire an agent</DialogTitle>
          <DialogDescription>
            {!canHire
              ? "Only the owner can hire an agent."
              : selectedDepartment
                ? `Choose a job in ${departmentName}, or make your own agent.`
                : "Pick the part of the company it will work in."}
          </DialogDescription>
        </DialogHeader>
        {canHire && !selectedDepartment ? (
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {FUNCTION_ORDER.map((functionId) => {
              const slot = slotFor(functionId);
              return (
                <li key={functionId}>
                  <Button
                    className="h-auto w-full justify-between py-3"
                    data-testid={`hire-chooser-${functionId}`}
                    onClick={() => {
                      if (hireChooserStepForSlot(slot) === "head") {
                        onChooseHead(functionId);
                      } else {
                        setSelectedDepartment(functionId);
                      }
                    }}
                    type="button"
                    variant="outline"
                  >
                    <span>{FUNCTION_DETAILS[functionId].name}</span>
                    <span className="text-xs font-normal text-muted-foreground">
                      {hireChoiceNote(slot)}
                    </span>
                  </Button>
                </li>
              );
            })}
          </ul>
        ) : null}
        {canHire && selectedDepartment ? (
          <ul className="m-0 flex list-none flex-col gap-2 p-0">
            {PREBUILT_SPECIALISTS.filter(
              (agent) => agent.part === selectedDepartment,
            ).map((agent) => {
              const jobId = prebuiltJobId(agent);
              if (!jobId) return null;
              const assignment = companyJobHeads.find(
                (head) =>
                  head.functionId === selectedDepartment &&
                  head.jobId === jobId &&
                  head.state === "filled" &&
                  Boolean(
                    head.assigneePubkey &&
                      companyJobAssigneeIsOnActiveTeam(
                        head.assigneePubkey,
                        members,
                      ),
                  ),
              );
              const assignee = assignment?.assigneePubkey
                ? members.find(
                    (member) =>
                      member.pubkey.toLowerCase() ===
                      assignment.assigneePubkey?.toLowerCase(),
                  )
                : undefined;
              return (
                <li key={agent.id}>
                  <Button
                    className="h-auto w-full justify-between py-3 text-left"
                    data-testid={`hire-chooser-job-${jobId}`}
                    disabled={Boolean(assignment) || !agent.available}
                    onClick={() =>
                      onChooseSpecialist(selectedDepartment, agent, jobId)
                    }
                    type="button"
                    variant="outline"
                  >
                    <span>{agent.job}</span>
                    <span className="text-xs font-normal text-muted-foreground">
                      {assignment
                        ? `${memberName(assignee)} hired`
                        : agent.available
                          ? "Hire"
                          : agent.unavailableReason || "Not available yet"}
                    </span>
                  </Button>
                </li>
              );
            })}
            {ownAgentJobsForMap(companyJobHeads, members)
              .filter(
                (job) =>
                  job.functionId === selectedDepartment &&
                  !PREBUILT_SPECIALISTS.some(
                    (agent) => prebuiltJobId(agent) === job.jobId,
                  ),
              )
              .map((job) => {
                const assignee = members.find(
                  (member) =>
                    member.pubkey.toLowerCase() ===
                    job.assigneePubkey.toLowerCase(),
                );
                return (
                  <li key={job.jobId}>
                    <Button
                      className="h-auto w-full justify-between py-3 text-left"
                      data-testid={`hire-chooser-job-${job.jobId}`}
                      disabled
                      type="button"
                      variant="outline"
                    >
                      <span>{job.name}</span>
                      <span className="text-xs font-normal text-muted-foreground">
                        {memberName(assignee)} hired
                      </span>
                    </Button>
                  </li>
                );
              })}
            <li>
              <Button
                className="h-auto w-full justify-between py-3"
                data-testid="hire-chooser-own-agent"
                onClick={() => onChooseOwnAgent(selectedDepartment)}
                type="button"
                variant="outline"
              >
                <span>Your own agent</span>
                <span className="text-xs font-normal text-muted-foreground">
                  Name a job
                </span>
              </Button>
            </li>
          </ul>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}
