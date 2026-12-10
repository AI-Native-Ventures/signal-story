import * as React from "react";

import {
  loadActiveCommunityId,
  loadCommunities,
} from "@/features/communities/communityStorage";
import { TENANT_COMMUNITY_UNKNOWN_MESSAGE } from "@/features/communities/tenantCommunity";
import { copyTextToSystemClipboard } from "@/shared/api/tauriMedia";
import {
  actionFailureFromError,
  logActionFailure,
  type ActionFailure,
} from "@/shared/lib/actionFailure";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/shared/ui/dialog";
import { ArrowRightGlyph } from "./DiscoveryIcons";
import { MultiCityLocationPicker } from "./MultiCityLocationPicker";
import { RunnerAvatar } from "./DiscoveryRunner";
import { BUDGET_USD_PER_PROSPECT } from "./discoveryCampaignContinuation";
import { MAX_TARGET, MIN_TARGET } from "./discoveryControllerContract";
import { formatCustomerPrice } from "./discoveryCustomerPricing";
import {
  attachNearbyLocations,
  readRecentDiscoveryLocations,
  rememberDiscoveryLocation,
  type DiscoveryLocation,
} from "./discoveryLocation";
import { searchDiscoveryLocations } from "./discoveryLocationClient";
import { discoveryStartRelayErrorDetails } from "./discoveryStartRelayErrorDetails";
import { SALES_NOT_ALLOWED_MESSAGE } from "./salesChannel";
import type {
  DiscoveryCampaignInput,
  DiscoveryRunner,
} from "./discoveryProvider";
import {
  emptyCampaignQualificationSettings,
  QUALIFICATION_SIGNAL_DEFINITIONS,
  RECOMMENDED_QUALIFY_SIGNALS,
  type CampaignQualificationSettings,
} from "./qualificationCampaign";
import type { QualifySignal } from "./businessRecordContract";

import "./colony3-discovery.css";

export type PendingCampaign = Pick<
  DiscoveryCampaignInput,
  | "audience"
  | "industryId"
  | "industryName"
  | "verticalId"
  | "verticalName"
  | "pickedTags"
>;

export type CampaignFormInput = {
  name: string;
  location: string;
  locationSelection: DiscoveryLocation;
  /** One selected place stays a normal campaign; two or more make a local group. */
  locations: DiscoveryLocation[];
  target: number;
  criteria: string;
  qualification: CampaignQualificationSettings;
};

const LOCATION_DEBOUNCE_MS = 250;

function discoveryActionFailure(error: unknown): ActionFailure {
  const message = error instanceof Error ? error.message : "";
  const failure = actionFailureFromError({
    action: "prospect-search",
    stage: "campaign-start",
    error,
    code:
      message === TENANT_COMMUNITY_UNKNOWN_MESSAGE
        ? "tenant_community_unknown"
        : message === SALES_NOT_ALLOWED_MESSAGE
          ? "sales_channel_not_allowed"
          : null,
  });
  logActionFailure(failure);
  const relayErrorDetails = discoveryStartRelayErrorDetails(error);
  return relayErrorDetails
    ? { ...failure, details: `${failure.details}\n${relayErrorDetails}` }
    : failure;
}

function activeRelayUrl(): string | null {
  const activeId = loadActiveCommunityId();
  return (
    loadCommunities().find((community) => community.id === activeId)
      ?.relayUrl ?? null
  );
}

function browserLocationStorage() {
  return typeof window === "undefined" ? null : window.localStorage;
}

/**
 * Keyboard-first location picker. Typing is deliberately not selection: place
 * names repeat across countries, so starting a paid search requires an exact
 * relay-geocoded result.
 */
function LocationCombobox({
  location,
  onLocationChange,
  onSelect,
  selected,
}: {
  location: string;
  onLocationChange: (location: string) => void;
  onSelect: (location: DiscoveryLocation | null) => void;
  selected: DiscoveryLocation | null;
}) {
  const inputId = React.useId();
  const listId = `${inputId}-options`;
  const [focused, setFocused] = React.useState(false);
  const [suggestions, setSuggestions] = React.useState<DiscoveryLocation[]>(
    () => readRecentDiscoveryLocations(browserLocationStorage()),
  );
  const [recents, setRecents] = React.useState<DiscoveryLocation[]>(() =>
    readRecentDiscoveryLocations(browserLocationStorage()),
  );
  const [activeIndex, setActiveIndex] = React.useState(-1);
  const [loading, setLoading] = React.useState(false);
  const [error, setError] = React.useState("");
  const query = location.trim();
  const relayUrl = activeRelayUrl();
  const hasE2eHook =
    typeof window !== "undefined" &&
    Boolean(window.__BUZZ_E2E_DISCOVERY_LOCATIONS__);
  const options = query.length < 2 ? recents : suggestions;
  const open = focused && options.length > 0;

  React.useEffect(() => {
    setActiveIndex(-1);
    if (query.length < 2) {
      setSuggestions(recents);
      setLoading(false);
      setError("");
      return;
    }
    if (!relayUrl && !hasE2eHook) {
      setSuggestions([]);
      setLoading(false);
      setError("Location suggestions need an active community connection.");
      return;
    }
    const controller = new AbortController();
    const timeout = window.setTimeout(() => {
      setLoading(true);
      setError("");
      void searchDiscoveryLocations({
        relayUrl: relayUrl ?? "wss://e2e.invalid",
        request: { query },
        signal: controller.signal,
      })
        .then((next) => {
          if (!controller.signal.aborted) setSuggestions(next);
        })
        .catch((searchError: unknown) => {
          if (controller.signal.aborted) return;
          setSuggestions([]);
          setError(
            searchError instanceof Error && searchError.message.trim()
              ? searchError.message
              : "Location suggestions are unavailable. Try again.",
          );
        })
        .finally(() => {
          if (!controller.signal.aborted) setLoading(false);
        });
    }, LOCATION_DEBOUNCE_MS);
    return () => {
      window.clearTimeout(timeout);
      controller.abort();
    };
  }, [hasE2eHook, query, recents, relayUrl]);

  function choose(next: DiscoveryLocation) {
    const selectedWithNearby = attachNearbyLocations(next, suggestions);
    const remembered = rememberDiscoveryLocation(
      browserLocationStorage(),
      selectedWithNearby,
    );
    setRecents(remembered);
    onLocationChange(selectedWithNearby.label);
    onSelect(selectedWithNearby);
    setFocused(false);
    setActiveIndex(-1);
  }

  function change(value: string) {
    onLocationChange(value);
    if (value.trim() !== selected?.label.trim()) onSelect(null);
  }

  function onKeyDown(event: React.KeyboardEvent<HTMLInputElement>) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setFocused(true);
      setActiveIndex((current) => Math.min(current + 1, options.length - 1));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setFocused(true);
      setActiveIndex((current) => Math.max(current - 1, 0));
    } else if (event.key === "Enter" && activeIndex >= 0) {
      const candidate = options[activeIndex];
      if (candidate) {
        event.preventDefault();
        choose(candidate);
      }
    } else if (event.key === "Escape") {
      setFocused(false);
      setActiveIndex(-1);
    }
  }

  const needsSelection = Boolean(query) && selected === null;
  return (
    <div className="c3d-field c3d-location-combobox">
      <label htmlFor={inputId}>Location</label>
      <div className="c3d-location-input-wrap">
        <input
          aria-activedescendant={
            activeIndex >= 0 ? `${listId}-${activeIndex}` : undefined
          }
          aria-autocomplete="list"
          aria-controls={listId}
          aria-describedby={`${inputId}-hint`}
          aria-expanded={open}
          aria-invalid={needsSelection || undefined}
          autoComplete="off"
          id={inputId}
          onBlur={() => window.setTimeout(() => setFocused(false), 120)}
          onChange={(event) => change(event.currentTarget.value)}
          onFocus={() => setFocused(true)}
          onKeyDown={onKeyDown}
          placeholder="Search a city, suburb, region or country"
          role="combobox"
          value={location}
        />
        {open ? (
          <div
            aria-label="Location suggestions"
            className="c3d-location-options"
            id={listId}
            role="listbox"
          >
            {options.map((option, index) => (
              <div
                aria-selected={activeIndex === index}
                className={activeIndex === index ? "is-active" : undefined}
                id={`${listId}-${index}`}
                key={`${option.label}-${option.latitude}-${option.longitude}`}
                onClick={() => choose(option)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    choose(option);
                  }
                }}
                onMouseDown={(event) => event.preventDefault()}
                role="option"
                tabIndex={-1}
              >
                <strong>{option.label}</strong>
                <span>{option.kind}</span>
              </div>
            ))}
          </div>
        ) : null}
      </div>
      <p className="c3d-location-hint" id={`${inputId}-hint`}>
        {loading
          ? "Finding places…"
          : needsSelection
            ? "Pick a place from the list before starting this search."
            : selected
              ? `Selected ${selected.label}.`
              : "Type at least two characters to find a place."}
      </p>
      {error ? (
        <p className="c3d-location-error" role="status">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** "Find the right fit." (`DiscoveryCampaignModal`, the form). */
export function DiscoveryCampaignDialog({
  onOpenChange,
  onSubmit,
  open,
  pending,
  runner,
  simulatedCosts,
  initialLocation,
  allowMultipleCities = true,
}: {
  onOpenChange: (open: boolean) => void;
  onSubmit: (input: CampaignFormInput) => Promise<void>;
  open: boolean;
  pending: PendingCampaign | null;
  /** Who will run the search; the line is left out when unknown. */
  runner: DiscoveryRunner | null;
  /** The test-build stand-in keeps the design's example wording. */
  simulatedCosts: boolean;
  initialLocation?: DiscoveryLocation | null;
  /** Widen search is intentionally one distinct campaign. */
  allowMultipleCities?: boolean;
}) {
  const [name, setName] = React.useState("");
  const [location, setLocation] = React.useState("");
  const [locationSelection, setLocationSelection] =
    React.useState<DiscoveryLocation | null>(null);
  const [locations, setLocations] = React.useState<DiscoveryLocation[]>([]);
  const [target, setTarget] = React.useState("100");
  const [criteria, setCriteria] = React.useState("");
  const [qualification, setQualification] =
    React.useState<CampaignQualificationSettings>(
      emptyCampaignQualificationSettings,
    );
  const [approved, setApproved] = React.useState(false);
  const [error, setError] = React.useState("");
  const [failure, setFailure] = React.useState<ActionFailure | null>(null);
  const [detailsCopied, setDetailsCopied] = React.useState(false);
  const [submitting, setSubmitting] = React.useState(false);
  const selectedCityCount = Math.max(locations.length, 1);
  const multiCity = allowMultipleCities && locations.length > 1;
  const perCityProviderBudget =
    Math.max(0, Number(target) || 0) * BUDGET_USD_PER_PROSPECT;
  const providerBudget = perCityProviderBudget * selectedCityCount;
  const targetField = (
    <div className="c3d-field c3mc-campaign-target">
      <label htmlFor="w10-campaign-target">
        {multiCity ? "Prospects per city" : "Prospect target"}
      </label>
      <input
        id="w10-campaign-target"
        max={MAX_TARGET}
        min={MIN_TARGET}
        onChange={(event) => setTarget(event.currentTarget.value)}
        required
        type="number"
        value={target}
      />
    </div>
  );

  React.useEffect(() => {
    if (!open || !pending) return;
    setName(`${pending.verticalName} prospects`);
    setLocation(initialLocation?.label ?? "");
    setLocationSelection(initialLocation ?? null);
    setLocations(initialLocation ? [initialLocation] : []);
    setTarget("100");
    setCriteria("");
    setQualification(emptyCampaignQualificationSettings());
    setApproved(false);
    setError("");
    setFailure(null);
    setDetailsCopied(false);
  }, [initialLocation, open, pending]);

  async function copyFailureDetails() {
    if (!failure) return;
    try {
      await copyTextToSystemClipboard(failure.details);
      setDetailsCopied(true);
    } catch {
      setDetailsCopied(false);
    }
  }

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setFailure(null);
    setDetailsCopied(false);
    const requested = Number(target);
    const selectedLocations = allowMultipleCities
      ? locations
      : locationSelection && location.trim() === locationSelection.label.trim()
        ? [locationSelection]
        : [];
    const firstLocation = selectedLocations[0] ?? null;
    if (!firstLocation) {
      setError(
        locations.length > 1
          ? "Pick at least one place from the list before starting this search."
          : "Pick a place from the list before starting this search.",
      );
      return;
    }
    if (
      (!allowMultipleCities && !location.trim()) ||
      !Number.isInteger(requested) ||
      requested < MIN_TARGET ||
      requested > MAX_TARGET
    ) {
      setError("Choose 1 to 2,000 prospects per city.");
      return;
    }
    if (!approved) {
      setError("Tick the box to approve the maximum budget.");
      return;
    }
    if (!name.trim()) {
      setError("Add a campaign name.");
      return;
    }
    setSubmitting(true);
    setError("");
    try {
      await onSubmit({
        name: name.trim(),
        location: firstLocation.label,
        locationSelection: firstLocation,
        locations: [...selectedLocations],
        target: requested,
        criteria,
        qualification,
      });
    } catch (startError) {
      const nextFailure = discoveryActionFailure(startError);
      setFailure(nextFailure);
      setError(nextFailure.message);
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        className="c3d-dialog c3d-dialog--form"
        data-testid="discovery-campaign-dialog"
        showCloseButton={false}
      >
        <div className="c3d-dialog-head">
          <p className="c3d-eyebrow">New discovery campaign</p>
          <DialogTitle className="c3d-dialog-title">
            Find the right fit.
          </DialogTitle>
          <DialogDescription className="c3d-dialog-sub">
            {pending
              ? `${pending.industryName} / ${pending.verticalName}`
              : "Choose a category."}
          </DialogDescription>
        </div>
        <form
          className="contents"
          noValidate
          onSubmit={(event) => void submit(event)}
        >
          <div className="c3d-field">
            <label htmlFor="w10-campaign-name">Campaign name</label>
            <input
              id="w10-campaign-name"
              onChange={(event) => setName(event.currentTarget.value)}
              required
              value={name}
            />
          </div>
          {allowMultipleCities ? (
            <>
              <MultiCityLocationPicker
                locations={locations}
                onChange={setLocations}
              />
              {multiCity ? (
                <>
                  <p className="c3mc-campaign-queue-hint">
                    {selectedCityCount <= 3
                      ? "One campaign per city. Signal Story searches them at the same time, so you can close this and come back."
                      : "One campaign per city. Signal Story searches 3 at a time, so you can close this and come back."}
                  </p>
                  <div className="c3mc-campaign-target-row">
                    {targetField}
                    <p
                      className="c3mc-campaign-total"
                      data-testid="multi-city-total"
                    >
                      <strong>
                        {selectedCityCount}{" "}
                        {selectedCityCount === 1 ? "campaign" : "campaigns"}
                      </strong>
                      {", up to "}
                      {Math.max(0, Number(target) || 0) * selectedCityCount}
                      {" prospects in all."}
                    </p>
                  </div>
                </>
              ) : (
                <div className="c3mc-single-city-target-row">{targetField}</div>
              )}
            </>
          ) : (
            <div className="c3d-field-row">
              <LocationCombobox
                location={location}
                onLocationChange={setLocation}
                onSelect={setLocationSelection}
                selected={locationSelection}
              />
              {targetField}
            </div>
          )}
          <fieldset
            aria-describedby="c3d-qualification-hint"
            className="c3d-qualification"
            data-testid="campaign-qualification-controls"
          >
            <legend>
              Check their websites
              <span className="c3d-qualification-free">Free, no AI</span>
              <span>Optional</span>
            </legend>
            <div className="c3d-qualification-card">
              <label className="c3d-qualification-enable">
                <input
                  checked={qualification.enabled}
                  data-testid="campaign-qualification-enabled"
                  onChange={(event) => {
                    const enabled = event.currentTarget.checked;
                    setQualification((current) => ({
                      ...current,
                      enabled,
                      failureReason: null,
                      phase:
                        current.phase === "failed" ? "idle" : current.phase,
                    }));
                  }}
                  type="checkbox"
                />
                <span>
                  After the search, look at each business's own website
                  <small id="c3d-qualification-hint">
                    Off by default. Switch it on to choose what to look for.
                    Signal Story does this on your computer while it is open,
                    with no AI and no cost. It notes simple facts you can filter
                    on and Scout can mention.
                  </small>
                </span>
              </label>
              <div
                aria-disabled={!qualification.enabled}
                className={`c3d-qualification-options${qualification.enabled ? "" : " is-disabled"}`}
              >
                <div className="c3d-qualification-options-head">
                  <span>What to look for</span>
                  <button
                    onClick={() =>
                      setQualification((current) => ({
                        ...current,
                        enabled: true,
                        selectedSignals: [...RECOMMENDED_QUALIFY_SIGNALS],
                      }))
                    }
                    type="button"
                  >
                    Select the 7 recommended
                  </button>
                </div>
                {[
                  "Website health",
                  "Customer reach",
                  "Marketing",
                  "Contact",
                ].map((group) => {
                  const definitions = QUALIFICATION_SIGNAL_DEFINITIONS.filter(
                    (entry) => entry.group === group,
                  );
                  return (
                    <div className="c3d-qualification-group" key={group}>
                      <strong>{group}</strong>
                      {definitions.map((definition) => {
                        if (definition.signal === "INCUMBENT_BUILDER") {
                          return null;
                        }
                        const signals: readonly QualifySignal[] =
                          definition.signal === "SITE_BUILDER"
                            ? ["SITE_BUILDER", "INCUMBENT_BUILDER"]
                            : [definition.signal];
                        const checked = signals.every((signal) =>
                          qualification.selectedSignals.includes(signal),
                        );
                        const label =
                          definition.signal === "SITE_BUILDER"
                            ? "Built with, and built by"
                            : definition.label;
                        const description =
                          definition.signal === "SITE_BUILDER"
                            ? "The website tool (Wix, WordPress) and any agency credit in the footer."
                            : definition.description;
                        return (
                          <label key={definition.signal}>
                            <input
                              checked={checked}
                              data-testid={`campaign-qualification-${definition.signal}`}
                              disabled={!qualification.enabled}
                              onChange={(event) => {
                                const checked = event.currentTarget.checked;
                                setQualification((current) => ({
                                  ...current,
                                  selectedSignals: checked
                                    ? [
                                        ...current.selectedSignals,
                                        ...signals.filter(
                                          (signal) =>
                                            !current.selectedSignals.includes(
                                              signal,
                                            ),
                                        ),
                                      ]
                                    : current.selectedSignals.filter(
                                        (signal) => !signals.includes(signal),
                                      ),
                                }));
                              }}
                              type="checkbox"
                            />
                            <span>
                              {label}
                              <small>{description}</small>
                            </span>
                          </label>
                        );
                      })}
                    </div>
                  );
                })}
                <p className="c3d-qualification-note">
                  Signal Story reads only each business&apos;s own public
                  website, a few pages at most, and respects sites that ask not
                  to be read. Anything it cannot check shows as{" "}
                  <strong>Not checked</strong>
                  {", never as a problem."}
                </p>
              </div>
            </div>
          </fieldset>
          <div className="c3d-field">
            <label htmlFor="w10-campaign-criteria">
              What makes a good fit? <span>Optional</span>
            </label>
            <textarea
              id="w10-campaign-criteria"
              onChange={(event) => setCriteria(event.currentTarget.value)}
              placeholder="For example, independent stores that carry locally made products…"
              rows={3}
              value={criteria}
            />
          </div>
          <div className="c3d-budget">
            <span>
              <strong>Maximum search budget</strong>
              <small>
                {multiCity
                  ? `${formatCustomerPrice(BUDGET_USD_PER_PROSPECT)} per new prospect, ${formatCustomerPrice(perCityProviderBudget)} per city. Businesses already in your Leads are not charged. This is the maximum you approve.`
                  : simulatedCosts
                    ? "Example pricing · Actual results and costs are simulated."
                    : `${formatCustomerPrice(BUDGET_USD_PER_PROSPECT)} per new prospect. Businesses already in your Leads are not charged. Website check adds no cost. This is the maximum you approve.`}
              </small>
            </span>
            <span
              className={`c3d-budget-amount${multiCity ? " c3mc-budget-amount" : ""}`}
            >
              {formatCustomerPrice(providerBudget)}
              {multiCity ? <small>{selectedCityCount} cities</small> : null}
            </span>
          </div>
          {runner ? (
            <div className="c3d-runner-line">
              <RunnerAvatar runner={runner} size={28} />
              <span>
                {multiCity
                  ? selectedCityCount <= 3
                    ? `${runner.name} runs the ${selectedCityCount} searches at the same time in the background and reports back in #Sales.`
                    : `${runner.name} runs the ${selectedCityCount} searches 3 at a time in the background and reports back in #Sales.`
                  : `${runner.name} runs the search in the background and reports back in #Sales.`}
              </span>
            </div>
          ) : null}
          <label className="c3d-approval">
            <input
              checked={approved}
              onChange={(event) => setApproved(event.currentTarget.checked)}
              type="checkbox"
            />
            {multiCity
              ? `I approve the maximum budget for all ${selectedCityCount} campaigns.`
              : "I approve this campaign’s maximum budget."}
          </label>
          {error ? (
            <div className="c3d-error" role="alert">
              {failure ? (
                <>
                  <strong>{failure.title}</strong>
                  <span>{error}</span>
                  <button
                    className="c3d-error-copy"
                    data-testid="discovery-failure-copy-details"
                    onClick={() => void copyFailureDetails()}
                    type="button"
                  >
                    {detailsCopied ? "Copied" : "Copy details"}
                  </button>
                </>
              ) : (
                error
              )}
            </div>
          ) : null}
          <div className="c3d-dialog-actions c3d-form-actions">
            <button
              className="c3d-btn c3d-btn--outline c3d-btn--lg c3d-btn--px20"
              disabled={submitting}
              onClick={() => onOpenChange(false)}
              type="button"
            >
              Cancel
            </button>
            <button
              className="c3d-btn c3d-btn--ink c3d-btn--lg c3d-btn--px22"
              disabled={submitting || !pending}
              type="submit"
            >
              {multiCity
                ? `Approve & start ${selectedCityCount}`
                : "Approve & start"}{" "}
              <ArrowRightGlyph size={16} />
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
