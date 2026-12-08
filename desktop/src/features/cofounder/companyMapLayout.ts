import { COMPANY_MAP_JOBS, FUNCTION_ORDER } from "./functions";
import type { FunctionId } from "./cofounderRecords";

export const COMPANY_MAP_SIZE = { width: 1400, height: 790 } as const;
export const COMPANY_MAP_CENTER = { x: 700, y: 395 } as const;

export type CompanyMapPoint = { x: number; y: number };
export type CompanyMapSide = -1 | 1;
export type CompanyMapJobPosition = {
  functionId: FunctionId;
  name: string;
  jobId?: string;
  assigneePubkey?: string;
  side: CompanyMapSide;
  point: CompanyMapPoint;
};
export type CompanyMapCustomJob = {
  functionId: FunctionId;
  jobId: string;
  name: string;
  assigneePubkey: string;
};
export type CompanyMapPartPosition = {
  functionId: FunctionId;
  side: CompanyMapSide;
  point: CompanyMapPoint;
};
export type CompanyMapLayout = {
  parts: CompanyMapPartPosition[];
  jobs: CompanyMapJobPosition[];
};

const PART_SIDE: Record<FunctionId, CompanyMapSide> = {
  sales: 1,
  finance: 1,
  operations: -1,
  customer_success: -1,
  brand: -1,
};

/** Returns the fixed side of a company function on the approved map layout. */
export function companyMapPartSide(functionId: FunctionId): CompanyMapSide {
  return PART_SIDE[functionId];
}

/**
 * Where each part sits on the approved board. These were measured when every
 * part carried a list of jobs; removing the jobs of four parts must not move
 * the parts, so the heights are fixed here rather than derived from job counts.
 */
const PART_Y: Record<FunctionId, number> = {
  sales: 239,
  operations: 151,
  customer_success: 387,
  finance: 562,
  brand: 623,
};

/** Rows between a part's jobs. */
const JOB_PITCH: Record<CompanyMapSide, number> = { 1: 54, [-1]: 48 };

/** Match the measured arm and job coordinates in the approved company board. */
export function buildCompanyMapLayout(
  customJobs: readonly CompanyMapCustomJob[] = [],
): CompanyMapLayout {
  const parts: CompanyMapPartPosition[] = FUNCTION_ORDER.map((functionId) => ({
    functionId,
    side: companyMapPartSide(functionId),
    point: {
      x: COMPANY_MAP_CENTER.x + companyMapPartSide(functionId) * 280,
      y: PART_Y[functionId],
    },
  }));
  const jobs: CompanyMapJobPosition[] = [];

  for (const functionId of FUNCTION_ORDER) {
    const names: {
      name: string;
      jobId?: string;
      assigneePubkey?: string;
    }[] = [
      ...COMPANY_MAP_JOBS[functionId].map((name) => ({ name })),
      ...customJobs
        .filter((job) => job.functionId === functionId)
        .map((job) => ({
          name: job.name,
          jobId: job.jobId,
          assigneePubkey: job.assigneePubkey,
        })),
    ];
    const side = companyMapPartSide(functionId);
    const pitch = JOB_PITCH[side];
    // A part's jobs are centred on the part.
    names.forEach(({ name, jobId, assigneePubkey }, index) => {
      jobs.push({
        functionId,
        name,
        ...(jobId ? { jobId } : {}),
        ...(assigneePubkey ? { assigneePubkey } : {}),
        side,
        point: {
          x: COMPANY_MAP_CENTER.x + side * 480,
          y: Math.round(
            PART_Y[functionId] + (index - (names.length - 1) / 2) * pitch,
          ),
        },
      });
    });
  }

  return { parts, jobs };
}

export const COMPANY_MAP_LAYOUT = buildCompanyMapLayout();

export function companyMapPartPosition(
  functionId: FunctionId,
): CompanyMapPoint {
  return (
    COMPANY_MAP_LAYOUT.parts.find((part) => part.functionId === functionId)
      ?.point ?? COMPANY_MAP_CENTER
  );
}

export function companyMapJobPosition(
  functionId: FunctionId,
  name: string,
): CompanyMapPoint {
  return (
    COMPANY_MAP_LAYOUT.jobs.find(
      (job) => job.functionId === functionId && job.name === name,
    )?.point ?? COMPANY_MAP_CENTER
  );
}

export function mapPercent(value: number, extent: number): string {
  return `${(value / extent) * 100}%`;
}
