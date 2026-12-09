import { t } from "@signal-story/i18n";
import {
  Breadcrumb,
  Button,
  Card,
  Modal,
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

export type StopListScreenProps = {
  vm: StopListVm;
  /** The admin filled in the "Add a number" dialog. The number leaves the screen here and is never drawn. */
  onAdd?: (number: string, said: string) => void;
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
  const close = () => {
    setAdding(false);
    setNumber("");
    setSaid("");
  };
  const save = () => {
    if (number.trim() === "") return;
    onAdd?.(number.trim(), said.trim());
    close();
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
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onExport?.()}
          >
            {t("outreach.stop.export")}
          </Button>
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
              number: t("outreach.stop.ending", { digits: row.endingDigits }),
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
        onClose={close}
        title={t("outreach.stop.addDialog.title")}
        footer={
          <>
            <Button size="admin-34" variant="secondary" onClick={close}>
              {t("outreach.stop.addDialog.cancel")}
            </Button>
            <Button size="admin-34" onClick={save}>
              {t("outreach.stop.addDialog.save")}
            </Button>
          </>
        }
      >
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
