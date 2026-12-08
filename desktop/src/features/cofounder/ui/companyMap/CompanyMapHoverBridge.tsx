import type { FunctionId } from "@/features/cofounder/cofounderRecords";
import type { CompanyMapLayout } from "@/features/cofounder/companyMapLayout";

export function CompanyMapHoverBridge({
  functionId,
  layout,
  onEnter,
  onLeave,
  onClick,
}: {
  functionId: FunctionId;
  layout: CompanyMapLayout;
  onEnter: () => void;
  onLeave: () => void;
  onClick: () => void;
}) {
  const jobs = layout.jobs.filter((job) => job.functionId === functionId);
  if (jobs.length === 0) return null;
  const part = layout.parts.find(
    (position) => position.functionId === functionId,
  )?.point;
  if (!part) return null;
  const partSide =
    layout.parts.find((position) => position.functionId === functionId)?.side ??
    1;
  const firstY = jobs[0]?.point.y ?? part.y;
  const lastY = jobs[jobs.length - 1]?.point.y ?? part.y;
  const left = partSide === 1 ? part.x + 44 : (jobs[0]?.point.x ?? part.x) + 24;

  return (
    <span
      aria-hidden="true"
      className="company-map-hover-bridge"
      onClick={onClick}
      onMouseEnter={onEnter}
      onMouseLeave={onLeave}
      style={{
        left,
        top: firstY - 24,
        width: 132,
        height: lastY - firstY + 48,
      }}
    />
  );
}
