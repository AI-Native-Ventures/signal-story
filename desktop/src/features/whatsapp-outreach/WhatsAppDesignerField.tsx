import * as React from "react";

import {
  useManagedAgentsQuery,
  usePersonasQuery,
} from "@/features/agents/hooks";
import { Button } from "@/shared/ui/button";
import {
  defaultDesigner,
  designerNote,
  designerOptions,
  type DesignerOption,
} from "./whatsappDesignerChoice";
import {
  useWhatsAppDesignersQuery,
  useWhatsAppStatusQuery,
} from "./whatsappOutreachQueries";

/**
 * The agents a lead can be given to for its design: all of the company's agents, with the ones
 * in Outreach marked. `ready` is true once every list has answered, so a default is only chosen
 * from the whole picture.
 */
export function useDesignerOptions() {
  const agents = useManagedAgentsQuery();
  const personas = usePersonasQuery();
  const outreach = useWhatsAppDesignersQuery(true);
  const status = useWhatsAppStatusQuery(true);
  const options = React.useMemo(
    () =>
      designerOptions({
        agents: agents.data ?? [],
        personas: personas.data ?? [],
        outreach: outreach.data ?? [],
      }),
    [agents.data, personas.data, outreach.data],
  );
  return {
    options,
    ready: !agents.isPending && !personas.isPending && !outreach.isPending,
    failed: outreach.isError && agents.isError,
    retry: () => {
      void outreach.refetch();
      void agents.refetch();
    },
    outreachChannelId: status.data?.outreachChannelId ?? null,
  };
}

/**
 * Who designs: one line with the chosen agent and a Change control, or the picker when nobody is
 * chosen yet. The Head of Brand is chosen at first, so the owner has nothing to set up.
 */
export function WhatsAppDesignerField({
  fieldId,
  onPick,
  options,
  picked,
  ready,
  failed,
  retry,
  remembered,
}: {
  fieldId: string;
  onPick: (pubkey: string) => void;
  options: readonly DesignerOption[];
  picked: string;
  ready: boolean;
  failed: boolean;
  retry: () => void;
  remembered: string | null;
}) {
  const [changing, setChanging] = React.useState(false);
  const chosen = options.find((option) => option.pubkey === picked);
  // Start on the default once, when every list has answered and nobody has chosen.
  const started = React.useRef(false);
  React.useEffect(() => {
    if (started.current || !ready) return;
    started.current = true;
    if (picked) return;
    const pick = defaultDesigner(options, remembered);
    if (pick) onPick(pick);
  }, [onPick, options, picked, ready, remembered]);

  const noAgents = ready && options.length === 0;
  const note = designerNote(chosen);
  const inOutreach = options.filter((option) => option.inOutreach);
  const outside = options.filter((option) => !option.inOutreach);
  const showLine = picked !== "" && !changing;
  const noteId = `${fieldId}-designer-note`;
  const option = (item: DesignerOption) => (
    <option key={item.pubkey} value={item.pubkey}>
      {item.name}
    </option>
  );
  return (
    <div className="c3wa-call-brief-field">
      {showLine ? (
        <div
          className="c3wa-design-designer"
          data-testid="whatsapp-design-brief-designer-line"
        >
          <p>
            Designer: <b>{chosen?.name ?? "The designer"}</b>
          </p>
          <Button
            aria-label="Change designer"
            data-testid="whatsapp-design-brief-designer-change"
            onClick={() => setChanging(true)}
            size="sm"
            type="button"
            variant="ghost"
          >
            Change
          </Button>
        </div>
      ) : (
        <>
          <label htmlFor={`${fieldId}-designer`}>Designer</label>
          <select
            aria-describedby={noteId}
            aria-required="true"
            data-testid="whatsapp-design-brief-designer"
            id={`${fieldId}-designer`}
            onChange={(event) => {
              const pubkey = event.currentTarget.value;
              onPick(pubkey);
              if (pubkey) setChanging(false);
            }}
            value={picked}
          >
            <option value="">Pick a designer</option>
            {picked && !chosen ? (
              <option value={picked}>The designer</option>
            ) : null}
            {inOutreach.length > 0 && outside.length > 0 ? (
              <>
                <optgroup label="In Outreach">
                  {inOutreach.map(option)}
                </optgroup>
                <optgroup label="Added to Outreach when you save">
                  {outside.map(option)}
                </optgroup>
              </>
            ) : (
              options.map(option)
            )}
          </select>
        </>
      )}
      <div id={noteId}>
        {!ready ? <p role="status">Loading agents…</p> : null}
        {note ? <p>{note}</p> : null}
        {noAgents ? <p>Hire an agent to design</p> : null}
        {failed ? (
          <p>
            Agents could not be loaded.{" "}
            <button
              className="c3wa-call-brief-retry"
              onClick={retry}
              type="button"
            >
              Try again
            </button>
          </p>
        ) : null}
      </div>
    </div>
  );
}
