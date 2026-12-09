import { t } from "@signal-story/i18n";
import {
  Breadcrumb,
  Button,
  Card,
  Modal,
  Notice,
  PageTitle,
  StatTile,
  Table,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { OutreachFrame, Pager, StatRow, StatSlot } from "./OutreachParts.tsx";
import type { StopListVm } from "./StopList.vm.ts";

// admin/StopList: the numbers we will not message again. Every number is shown as "Ending" and its last 4 digits: the
// view model has no field that could hold a full number (see StopList.vm.ts and StopList.types.test.ts).

const TITLE_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};

/** At most the last 4 digits, whatever the view model holds: a longer value (or one with spaces or a plus) never reaches the page. */
function lastFour(value: string): string {
  return value.replace(/\D/g, "").slice(-4);
}

export type StopListScreenProps = {
  vm: StopListVm;
  /**
   * The admin filled in the "Add a number" dialog. The number leaves the screen here and is never drawn.
   * Resolve when the number is on the stop list. Reject (or throw) when it is not: the dialog then stays open with the
   * typed number and an error, so the admin never believes a number is blocked when the add failed.
   */
  onAdd?: (number: string, said: string) => Promise<void> | void;
  onExport?: () => void;
  /** Open the business behind a stop (`StopRowVm.id`). */
  onOpen?: (id: string) => void;
  onPage?: (direction: "previous" | "next") => void;
};

/** The stop list: three counts, then the rows with the number masked to its last 4 digits. */
export function StopListScreen({
  vm,
  onAdd,
  onExport,
  onOpen,
  onPage,
}: StopListScreenProps) {
  const [adding, setAdding] = useState(false);
  const [number, setNumber] = useState("");
  const [said, setSaid] = useState("");
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const close = () => {
    setAdding(false);
    setNumber("");
    setSaid("");
    setFailed(false);
  };
  // Closes and clears only when onAdd succeeds. A rejection keeps the dialog open with what was typed.
  const save = async () => {
    if (saving || !onAdd || number.trim() === "") return;
    setSaving(true);
    setFailed(false);
    try {
      await onAdd(number.trim(), said.trim());
      close();
    } catch {
      setFailed(true);
    } finally {
      setSaving(false);
    }
  };
  return (
    <OutreachFrame minHeight={860}>
      <Breadcrumb
        items={[
          { label: t("shells.adminNav.items.outreach"), href: "#outreach" },
        ]}
      />
      <div style={TITLE_ROW}>
        <PageTitle surface="admin">{t("outreach.stop.title")}</PageTitle>
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => setAdding(true)}
          >
            {t("outreach.stop.add")}
          </Button>
          {vm.canExport ? (
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => onExport?.()}
            >
              {t("outreach.stop.export")}
            </Button>
          ) : null}
        </div>
      </div>
      <StatRow>
        <StatSlot>
          <StatTile label={t("outreach.stop.onList")} value={vm.onList} />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("outreach.stop.addedThisWeek")}
            value={vm.addedThisWeek}
          />
        </StatSlot>
        <StatSlot>
          <StatTile label={t("outreach.stop.heldBack")} value={vm.heldBack} />
        </StatSlot>
      </StatRow>
      <Card>
        <Table
          label={t("outreach.stop.label")}
          columns={[
            { key: "business", header: t("outreach.stop.business") },
            { key: "number", header: t("outreach.stop.number") },
            { key: "said", header: t("outreach.stop.said") },
            { key: "when", header: t("outreach.stop.when") },
            { key: "campaign", header: t("outreach.stop.campaign") },
            { key: "open", header: "", align: "right" },
          ]}
          rows={vm.rows.map((row) => ({
            id: row.id,
            cells: {
              business: <b>{row.business}</b>,
              number: t("outreach.stop.ending", {
                digits: lastFour(row.endingDigits),
              }),
              said: row.said,
              when: row.when,
              campaign: row.campaign,
              open: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  onClick={() => onOpen?.(row.id)}
                >
                  {t("outreach.stop.open")}
                </Button>
              ),
            },
          }))}
        />
        <Pager page={vm.page} onPage={onPage} />
      </Card>
      <Modal
        open={adding}
        onClose={() => {
          if (!saving) close();
        }}
        title={t("outreach.stop.addDialog.title")}
        footer={
          <>
            <Button
              size="admin-34"
              variant="secondary"
              disabled={saving}
              onClick={close}
            >
              {t("outreach.stop.addDialog.cancel")}
            </Button>
            <Button size="admin-34" loading={saving} onClick={save}>
              {t("outreach.stop.addDialog.save")}
            </Button>
          </>
        }
      >
        {failed ? (
          <Notice surface="admin" tone="danger">
            {t("outreach.stop.addDialog.failed")}
          </Notice>
        ) : null}
        <TextField
          label={t("outreach.stop.addDialog.number")}
          type="tel"
          autoComplete="off"
          value={number}
          onChange={setNumber}
        />
        <TextField
          label={t("outreach.stop.addDialog.said")}
          autoComplete="off"
          value={said}
          onChange={setSaid}
        />
      </Modal>
    </OutreachFrame>
  );
}
