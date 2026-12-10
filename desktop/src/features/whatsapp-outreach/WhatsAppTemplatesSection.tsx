import * as React from "react";

import { SettingsOptionGroup } from "@/features/settings/ui/SettingsOptionGroup";
import { Button } from "@/shared/ui/button";
import { cn } from "@/shared/lib/cn";
import { useWhatsAppNumberTemplatesQuery } from "./whatsappOutreachQueries";
import { whatsappNumberState, type WhatsAppNumber } from "./whatsappNumbers";
import {
  whatsappTemplateDisplayTitle,
  whatsappTemplateMetaName,
  type WhatsAppTemplate,
} from "./whatsappOutreachModels";
import "./whatsappNumbers.css";

const TEMPLATE_GROUPS = ["Openers", "Follow-ups", "Payments", "Other"] as const;
const TEMPLATE_ORDER = [
  "hl_vb",
  "hl_hs_v1",
  "hl_hs_v2",
  "hl_hs_v3",
  "hl_ns_v1",
  "hl_ns_v2",
  "hl_ns_v3",
  "hl_ns_v4",
  "hl_ns_v5",
  "hl_fu_v1",
  "hl_fu_v2",
  "hl_pay",
] as const;

function orderTemplates(templates: readonly WhatsAppTemplate[]) {
  const rank = new Map<string, number>(
    TEMPLATE_ORDER.map((name, index) => [name, index]),
  );
  return [...templates].sort((left, right) => {
    const leftRank = rank.get(left.name) ?? Number.MAX_SAFE_INTEGER;
    const rightRank = rank.get(right.name) ?? Number.MAX_SAFE_INTEGER;
    return leftRank - rightRank || left.name.localeCompare(right.name);
  });
}

function templateGroup(
  template: WhatsAppTemplate,
): (typeof TEMPLATE_GROUPS)[number] {
  if (template.name.startsWith("hl_fu_")) return "Follow-ups";
  if (template.name === "hl_pay") return "Payments";
  if (template.name.startsWith("hl_") || template.name === "hello_world") {
    return "Openers";
  }
  return "Other";
}

function templatePreview(template: WhatsAppTemplate) {
  const firstLine = template.body.split("\n", 1)[0] ?? template.body;
  const segments = firstLine.split(/(\{\{\d+\}\})/gu);
  const slotLabels = ["business type", "area", "preview link"];
  let position = 0;
  const keyedSegments = segments.map((segment) => {
    const keyedSegment = { key: `${position}:${segment}`, segment };
    position += segment.length;
    return keyedSegment;
  });

  return keyedSegments.map(({ key, segment }) => {
    const slot = /^\{\{(\d+)\}\}$/u.exec(segment);
    if (!slot) return <React.Fragment key={key}>{segment}</React.Fragment>;
    const label = slotLabels[Number(slot[1]) - 1] ?? "detail";
    return <em key={key}>{label}</em>;
  });
}

function templateBodyPreview(template: WhatsAppTemplate) {
  const segments = template.body.split(/(\{\{\d+\}\})/gu);
  const slotLabels = ["business type", "area", "preview link"];
  let position = 0;
  const keyedSegments = segments.map((segment) => {
    const keyedSegment = { key: `${position}:${segment}`, segment };
    position += segment.length;
    return keyedSegment;
  });
  return keyedSegments.map(({ key, segment }) => {
    const slot = /^\{\{(\d+)\}\}$/u.exec(segment);
    if (!slot) return <React.Fragment key={key}>{segment}</React.Fragment>;
    const label = slotLabels[Number(slot[1]) - 1] ?? "detail";
    return <em key={key}>{label}</em>;
  });
}

function TemplateRow({
  canManage,
  onRename,
  template,
}: {
  canManage: boolean;
  onRename: (template: WhatsAppTemplate, title: string) => Promise<void>;
  template: WhatsAppTemplate;
}) {
  const [expanded, setExpanded] = React.useState(template.name === "hl_vb");
  const [editing, setEditing] = React.useState(false);
  const [title, setTitle] = React.useState(template.title);
  const [saving, setSaving] = React.useState(false);
  const metaName = whatsappTemplateMetaName(template, expanded);
  const detailsRef = React.useRef<HTMLDetailsElement>(null);

  React.useEffect(() => setTitle(template.title), [template.title]);

  async function submitTitle(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const trimmed = title.trim();
    if (!trimmed || trimmed.length > 80) return;
    setSaving(true);
    try {
      await onRename(template, trimmed);
      setEditing(false);
    } finally {
      setSaving(false);
    }
  }

  return (
    <details
      className="c3wa-template"
      data-testid={`whatsapp-template-${template.name}`}
      onToggle={(event) => setExpanded(event.currentTarget.open)}
      open={expanded}
      ref={detailsRef}
    >
      <summary className="c3wa-template-summary">
        <span aria-hidden="true" className="c3wa-template-chevron">
          ›
        </span>
        <span className="c3wa-template-copy">
          <strong>{whatsappTemplateDisplayTitle(template)}</strong>
          <span className="c3wa-template-preview">
            {templatePreview(template)}
          </span>
        </span>
        <span
          className={cn(
            "c3wa-template-category",
            template.category.toLocaleUpperCase() === "UTILITY"
              ? "is-utility"
              : "is-marketing",
          )}
        >
          {template.category.toLocaleLowerCase()}
        </span>
        <span
          className={cn(
            "c3wa-template-status",
            template.status.toLocaleUpperCase() === "APPROVED"
              ? "is-approved"
              : "is-pending",
          )}
        >
          {template.status.toLocaleUpperCase() === "APPROVED"
            ? "✓ Approved"
            : template.status.toLocaleLowerCase()}
        </span>
        {canManage ? (
          <Button
            className="c3wa-template-rename"
            onClick={(event) => {
              event.preventDefault();
              event.stopPropagation();
              if (detailsRef.current) detailsRef.current.open = true;
              setExpanded(true);
              setEditing(true);
            }}
            size="sm"
            type="button"
            variant="outline"
          >
            Rename
          </Button>
        ) : null}
      </summary>
      <div className="c3wa-template-details">
        <p className="c3wa-template-body">{templateBodyPreview(template)}</p>
        {template.buttons.length ? (
          <div className="c3wa-template-buttons">
            {template.buttons.map((button) => (
              <span key={`${button.type}:${button.text}`}>{button.text}</span>
            ))}
          </div>
        ) : null}
        <p className="c3wa-template-meta">
          <span>Meta name:</span> <strong>{metaName}</strong>
        </p>
        {template.proposedTitle ? (
          <p className="c3wa-proposed-title">
            Suggested by an agent: <strong>{template.proposedTitle}</strong>
          </p>
        ) : null}
        {editing ? (
          <form
            className="c3wa-title-edit"
            onSubmit={(event) => void submitTitle(event)}
          >
            <label
              className="c3wa-sr-only"
              htmlFor={`wa-template-title-${template.name}`}
            >
              Signal Story display title
            </label>
            <input
              id={`wa-template-title-${template.name}`}
              maxLength={80}
              onChange={(event) => setTitle(event.currentTarget.value)}
              value={title}
            />
            <Button
              disabled={!canManage || saving || !title.trim()}
              type="submit"
            >
              {saving ? "Saving" : "Save title"}
            </Button>
            <Button
              onClick={() => setEditing(false)}
              type="button"
              variant="outline"
            >
              Cancel
            </Button>
          </form>
        ) : null}
      </div>
    </details>
  );
}

function numberOptionLabel(number: WhatsAppNumber): string {
  const phone = number.displayPhoneNumber ?? "WhatsApp number";
  return number.verifiedName ? `${phone} · ${number.verifiedName}` : phone;
}

/**
 * The Templates part of WhatsApp settings: one number's templates and their status, picked with
 * one control. A relay that cannot answer per number (no per-number status on its merged list)
 * gets today's single merged list with no picker.
 */
export function WhatsAppTemplatesSection({
  busy,
  canManage,
  mergedTemplates,
  numbers,
  numbersReported,
  onRename,
  onSync,
  syncing,
}: {
  busy: boolean;
  canManage: boolean;
  /** The company's merged list: what an older relay answers, and the capability signal. */
  mergedTemplates: readonly WhatsAppTemplate[];
  numbers: readonly WhatsAppNumber[];
  numbersReported: boolean;
  onRename: (template: WhatsAppTemplate, title: string) => Promise<void>;
  onSync: () => void;
  syncing: boolean;
}) {
  const perNumber =
    numbersReported &&
    numbers.length > 0 &&
    mergedTemplates.some((template) => template.numbers !== null);
  const [picked, setPicked] = React.useState<string | null>(null);
  // Default: the first number that can send, else the first.
  const defaultNumber =
    numbers.find((number) => whatsappNumberState(number, false).sending) ??
    numbers[0];
  const selected =
    numbers.find((number) => number.connectionId === picked) ?? defaultNumber;
  const numberQuery = useWhatsAppNumberTemplatesQuery(
    selected?.connectionId ?? null,
    perNumber,
  );
  const templates = perNumber ? (numberQuery.data ?? []) : mergedTemplates;
  const loading = perNumber && numberQuery.isPending;
  const orderedTemplates = React.useMemo(
    () => orderTemplates(templates),
    [templates],
  );
  const hasApproved = templates.some(
    (template) => template.status.toLocaleUpperCase() === "APPROVED",
  );
  return (
    <section className="c3wa-templates-section" id="wa-templates">
      <header className="c3wa-templates-head">
        <div>
          <h2>Templates</h2>
          <p>
            Approved by Meta. A first message always uses one of these. Rename
            any of them so they’re easy to tell apart.
          </p>
        </div>
        {canManage ? (
          <Button
            disabled={busy || syncing}
            onClick={onSync}
            type="button"
            variant="outline"
          >
            {syncing ? "Syncing…" : "Sync from Meta"}
          </Button>
        ) : null}
      </header>
      {perNumber && numbers.length > 1 ? (
        <div className="c3wa-template-number">
          <label htmlFor="wa-templates-number">Templates for</label>
          <select
            className="cs-input"
            data-testid="whatsapp-templates-number"
            id="wa-templates-number"
            onChange={(event) => setPicked(event.currentTarget.value)}
            value={selected?.connectionId ?? ""}
          >
            {numbers.map((number) => (
              <option key={number.connectionId} value={number.connectionId}>
                {numberOptionLabel(number)}
              </option>
            ))}
          </select>
        </div>
      ) : null}
      <div className="c3wa-templates">
        {loading ? (
          <p aria-busy="true" className="c3wa-empty" role="status">
            Loading templates…
          </p>
        ) : null}
        {perNumber && numberQuery.isError ? (
          <p className="c3wa-empty" role="alert">
            {numberQuery.error instanceof Error
              ? numberQuery.error.message
              : "This number's templates could not be loaded."}
          </p>
        ) : null}
        {perNumber && !loading && !numberQuery.isError && !hasApproved ? (
          <p className="c3wa-empty" data-testid="whatsapp-templates-none">
            No approved templates on this number yet.
          </p>
        ) : null}
        {TEMPLATE_GROUPS.map((group) => {
          const grouped = orderedTemplates.filter(
            (template) => templateGroup(template) === group,
          );
          if (!grouped.length) return null;
          return (
            <section
              aria-label={`${group} templates`}
              className="c3wa-template-group"
              key={group}
            >
              <h3>
                {group}
                <span> · {grouped.length}</span>
              </h3>
              <SettingsOptionGroup className="c3wa-group c3wa-template-group-card">
                {grouped.map((template) => (
                  <TemplateRow
                    canManage={canManage}
                    key={`${selected?.connectionId ?? "all"}:${template.name}:${template.language}`}
                    onRename={onRename}
                    template={template}
                  />
                ))}
              </SettingsOptionGroup>
            </section>
          );
        })}
        {!perNumber && templates.length === 0 ? (
          <p className="c3wa-empty">No templates were returned by Meta.</p>
        ) : null}
      </div>
      <p className="c3wa-free-text-note">
        Free text goes out only within 24 hours of a contact’s last message.
      </p>
    </section>
  );
}
