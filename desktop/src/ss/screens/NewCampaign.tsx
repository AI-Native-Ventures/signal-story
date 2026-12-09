import { t } from "@signal-story/i18n";
import {
  AdminNav,
  Button,
  Checkbox,
  ChoicePill,
  ModalSurface,
  TextArea,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import {
  type NewCampaignDraft,
  type NewCampaignVm,
  canApprove,
  formatRand,
  parseRandToCents,
  parseTarget,
} from "./NewCampaign.vm.ts";

// admin/NewCampaign: the nav beside a page that is the modal backdrop colour, with the "New discovery campaign" box on
// it. The box is the library's admin ModalSurface; the page (a backdrop is not an AdminShell page) and the form rows are
// drawn here from tokens and literal layout sizes. Text has no library component yet, so it takes the type tokens.
const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  minHeight: 860,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const BACKDROP: CSSProperties = {
  flex: "999 1 560px",
  minWidth: 0,
  boxSizing: "border-box",
  padding: "48px var(--ss-space-32)",
  display: "flex",
  justifyContent: "center",
  alignItems: "flex-start",
  background: "var(--ss-color-scrim-admin)",
};
const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-14)",
};
const CELL: CSSProperties = { flex: "1 1 240px", minWidth: 0 };
const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const FIELD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const OPTIONAL: CSSProperties = {
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const BUDGET: CSSProperties = { ...ROW, alignItems: "flex-end" };
// The board draws this row as a <button>, which carries the browser's 6px side padding: the tick sits 6 in and the label
// wraps a word sooner. The board is the truth, so the row keeps that padding.
const APPROVE: CSSProperties = {
  flex: "2 1 280px",
  boxSizing: "border-box",
  padding: "0 6px",
  display: "flex",
  alignItems: "center",
  height: 44,
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};

/** The form to start a discovery campaign. "Approve and start" stays disabled until `canApprove` says the draft is ready. */
export function NewCampaignScreen({
  vm,
  onSubmit,
  onAddType,
}: {
  vm: NewCampaignVm;
  onSubmit?: (draft: NewCampaignDraft) => void;
  /** The "Add a type" pill: the screen that owns the list of types opens its picker. */
  onAddType?: () => void;
}) {
  const [name, setName] = useState(vm.name);
  const [typeIds, setTypeIds] = useState(vm.typeIds);
  const [location, setLocation] = useState(vm.location);
  const [target, setTarget] = useState(
    vm.target === null ? "" : String(vm.target),
  );
  const [fitNote, setFitNote] = useState(vm.fitNote);
  const [budget, setBudget] = useState(formatRand(vm.budgetCents));
  const [budgetApproved, setBudgetApproved] = useState(vm.budgetApproved);
  const typesId = useId();
  const fitId = useId();

  const draft: NewCampaignDraft = {
    name,
    typeIds,
    location,
    target: parseTarget(target),
    fitNote,
    budgetCents: parseRandToCents(budget),
    budgetApproved,
  };
  const ready = canApprove(draft);

  return (
    <div style={ROOT}>
      <AdminNav active="leads" counts={{ needs: vm.needsCount }} />
      <main style={BACKDROP}>
        <ModalSurface
          surface="admin"
          eyebrow={t("newCampaign.eyebrow")}
          title={t("newCampaign.title")}
          footer={
            <>
              <Button size="admin-34" variant="secondary" href="#cancel">
                {t("newCampaign.cancel")}
              </Button>
              <Button
                size="admin-40"
                disabled={!ready}
                onClick={() => {
                  if (ready) onSubmit?.(draft);
                }}
              >
                {t("newCampaign.start")}
              </Button>
            </>
          }
        >
          <div style={ROW}>
            <div style={CELL}>
              <TextField
                label={t("newCampaign.name")}
                value={name}
                onChange={setName}
              />
            </div>
          </div>
          {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
          <div style={GROUP} role="group" aria-labelledby={typesId}>
            <span id={typesId} style={LABEL}>
              {t("newCampaign.types")}
            </span>
            <div style={PILLS}>
              {vm.typeOptions.map((option) => (
                <ChoicePill
                  key={option.id}
                  surface="admin"
                  selected={typeIds.includes(option.id)}
                  onChange={(on) =>
                    setTypeIds(
                      on
                        ? [...typeIds, option.id]
                        : typeIds.filter((id) => id !== option.id),
                    )
                  }
                >
                  {option.label}
                </ChoicePill>
              ))}
              <ChoicePill
                surface="admin"
                selected={false}
                onChange={() => onAddType?.()}
              >
                {t("newCampaign.addType")}
              </ChoicePill>
            </div>
          </div>
          <div style={ROW}>
            <div style={CELL}>
              <TextField
                label={t("newCampaign.location")}
                placeholder={t("newCampaign.locationPlaceholder")}
                value={location}
                onChange={setLocation}
              />
            </div>
            <div style={CELL}>
              <TextField
                label={t("newCampaign.target")}
                value={target}
                onChange={setTarget}
              />
            </div>
          </div>
          <div style={FIELD}>
            <label htmlFor={fitId} style={LABEL}>
              {t("newCampaign.fit")}{" "}
              <span style={OPTIONAL}>{t("newCampaign.optional")}</span>
            </label>
            <TextArea
              id={fitId}
              rows={3}
              value={fitNote}
              onChange={setFitNote}
            />
          </div>
          <div style={BUDGET}>
            <div style={CELL}>
              <TextField
                label={t("newCampaign.budget")}
                value={budget}
                onChange={setBudget}
              />
            </div>
            <div style={APPROVE}>
              <Checkbox
                surface="admin"
                checked={budgetApproved}
                onChange={setBudgetApproved}
                visibleLabel={t("newCampaign.approve")}
              />
            </div>
          </div>
        </ModalSurface>
      </main>
    </div>
  );
}
