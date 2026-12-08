import type { ReactNode } from "react";

/** The line that joins one step to the next (admin/SettingsRules). Decorative: the order is the list's. */
export function StepConnector() {
  return <span aria-hidden="true" className="ss-step-connector" />;
}

export type StepFlowProps = {
  /** Names the list for screen readers, for example "When an owner goes quiet". */
  label: string;
  /** The steps: `StepFlowItem`s. */
  children: ReactNode;
};

/** Steps in a row that wrap, one after the other. An ordered list: the steps have an order. */
export function StepFlow({ label, children }: StepFlowProps) {
  return (
    <ol className="ss-step-flow" aria-label={label}>
      {children}
    </ol>
  );
}

export type StepFlowItemProps = {
  /** The step's heading, drawn bold. Leave it out when a `control` is the heading. */
  title?: string;
  /** A field and its unit in place of a title ("72 hours"). */
  control?: ReactNode;
  /** The last step has no line after it. */
  last?: boolean;
  /** What happens at this step. */
  children: ReactNode;
};

/** One step: a heading or a field, the line to the next step, then a sentence. */
export function StepFlowItem({ title, control, last = false, children }: StepFlowItemProps) {
  return (
    <li className="ss-step-flow__item">
      <div className="ss-step-flow__head">
        {title === undefined ? null : <span className="ss-step-flow__title">{title}</span>}
        {control}
        {last ? null : <StepConnector />}
      </div>
      <span className="ss-step-flow__text">{children}</span>
    </li>
  );
}
