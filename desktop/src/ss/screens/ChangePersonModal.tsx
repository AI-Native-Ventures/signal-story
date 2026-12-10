import { t } from "@signal-story/i18n";
import { Button, HairlineRow, Modal, Notice, Radio } from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { hasRoom, type RoomRow } from "./Support.vm.ts";

// Change who looks after a client: a dialog of one radio row per person with room, then Change. Not drawn on any board (ruling
// 13), canary only. A client with an open question gets a warning line first, above the rows. A person with no room is shown,
// not pickable. The pick is the dialog's own until Change; it starts empty each time the dialog opens for a client, so a pick
// can never carry over to another client.

export type ChangePersonModalProps = {
  /** Null while the dialog is closed. */
  client: {
    id: string;
    name: string;
    /** The person who looks after the client today. */
    supporter: string;
    openQuestions: number;
  } | null;
  /** The people the client could move to (never the person already looking after them). */
  candidates: readonly RoomRow[];
  onClose: () => void;
  /** Change was pressed with a person picked. Sent once until it settles; the dialog closes when it succeeds. */
  onConfirm?: (clientId: string, personId: string) => Promise<void> | void;
};

const BODY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  color: "var(--ss-color-muted)",
};
const LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  minWidth: "20rem",
};
const ROW_TEXT: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  width: "100%",
};
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };

function Body({
  client,
  candidates,
  onClose,
  onConfirm,
}: Omit<ChangePersonModalProps, "client"> & {
  client: NonNullable<ChangePersonModalProps["client"]>;
}) {
  const [picked, setPicked] = useState<string | null>(null);
  const choice = candidates.find((c) => c.id === picked && hasRoom(c));
  const change = useGuardedAction(async () => {
    if (!choice) return;
    await onConfirm?.(client.id, choice.id);
    onClose();
  }, "Change person");
  return (
    <Modal
      open
      onClose={() => {
        if (!change.pending) onClose();
      }}
      eyebrow={t("p5.support.change.eyebrow")}
      title={t("p5.support.change.title", { client: client.name })}
      footer={
        <>
          <Button size="admin-34" variant="secondary" onClick={onClose}>
            {t("p5.support.change.cancel")}
          </Button>
          <Button
            size="admin-40"
            disabled={choice === undefined}
            loading={change.pending}
            onClick={() => change.run()}
          >
            {t("p5.support.change.confirm")}
          </Button>
        </>
      }
    >
      {client.openQuestions > 0 ? (
        <Notice surface="admin" tone="attention">
          {t("p5.support.change.warning", { client: client.name })}
        </Notice>
      ) : null}
      <p style={BODY}>
        {t("p5.support.change.body", {
          client: client.name,
          supporter: client.supporter,
        })}
      </p>
      <div
        role="radiogroup"
        aria-label={t("p5.support.change.group", { client: client.name })}
        style={LIST}
      >
        {candidates.map((person, index) => (
          <HairlineRow
            key={person.id}
            surface="admin"
            ruled={index < candidates.length - 1}
          >
            <Radio
              checked={picked === person.id}
              disabled={!hasRoom(person)}
              onSelect={() => setPicked(person.id)}
              visibleLabel={
                <span style={ROW_TEXT}>
                  <span>{person.name}</span>
                  <span style={MUTED}>
                    {hasRoom(person)
                      ? t("p5.support.roomOf", {
                          taking: person.taking,
                          max: person.max,
                        })
                      : t("p5.support.change.full")}
                  </span>
                </span>
              }
            />
          </HairlineRow>
        ))}
      </div>
      {change.failed ? (
        <Notice surface="admin" tone="danger">
          {t("p5.support.change.failed")}
        </Notice>
      ) : null}
    </Modal>
  );
}

/** The change dialog. Closed while `client` is null. A different client starts a fresh dialog (no pick carried over). */
export function ChangePersonModal(props: ChangePersonModalProps) {
  const { client } = props;
  if (client === null) return null;
  return <Body key={client.id} {...props} client={client} />;
}
