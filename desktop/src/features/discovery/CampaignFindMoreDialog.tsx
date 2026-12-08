import * as React from "react";

import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/shared/ui/dialog";
import { findMoreAreaPreview } from "./CampaignHelpers";
import { CloseGlyph, PinGlyph, PlusGlyph } from "./DiscoveryIcons";
import { shortAreaName } from "./discoveryCampaignAreas";
import {
  DEFAULT_FIND_MORE_COUNT,
  MAX_FIND_MORE_COUNT,
  validFindMoreCount,
} from "./discoveryCampaignContinuation";
import { formatCustomerPrice } from "./discoveryCustomerPricing";
import type {
  DiscoveryCampaign,
  DiscoveryContinuation,
} from "./discoveryProvider";

import "./colony3-discovery.css";

function areaLabel(label: string): string {
  const parts = label.split(",").map((part) => part.trim());
  const name = shortAreaName(label);
  const province =
    parts.at(-1)?.toLocaleLowerCase() === "south africa" ? parts.at(-2) : null;
  return province ? `${name}, ${province}` : name;
}

export function CampaignFindMoreDialog({
  campaign,
  getContinuation,
  onClose,
  onStart,
  open,
}: {
  campaign: DiscoveryCampaign;
  getContinuation: (additionalTarget: number) => DiscoveryContinuation | null;
  onClose: () => void;
  onStart: (additionalTarget: number) => Promise<void>;
  open: boolean;
}) {
  const [count, setCount] = React.useState(String(DEFAULT_FIND_MORE_COUNT));
  const [starting, setStarting] = React.useState(false);
  const [failure, setFailure] = React.useState<string | null>(null);
  const requested = Number(count);
  const valid = validFindMoreCount(requested);
  const continuation = open && valid ? getContinuation(requested) : null;
  const areas = continuation?.nextAreas ?? findMoreAreaPreview(campaign);
  const unavailable = continuation?.state === "unavailable";

  React.useEffect(() => {
    if (!open) return;
    setCount(String(DEFAULT_FIND_MORE_COUNT));
    setFailure(null);
  }, [open]);

  async function start(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!valid || !continuation || unavailable) return;
    setStarting(true);
    setFailure(null);
    try {
      await onStart(requested);
    } catch (error) {
      setFailure(
        error instanceof Error ? error.message : "The search could not start.",
      );
    } finally {
      setStarting(false);
    }
  }

  return (
    <Dialog
      onOpenChange={(isOpen) => {
        if (!isOpen) onClose();
      }}
      open={open}
    >
      <DialogContent
        className="c3d-dialog c3d-dialog--run c3d-dialog--find-more"
        data-testid="campaign-find-more-dialog"
        showCloseButton={false}
      >
        <div className="c3d-dialog-head-row">
          <div>
            <DialogTitle className="text-2xl font-extrabold tracking-tight">
              Find more prospects.
            </DialogTitle>
            <DialogDescription
              className="c3d-find-more-dialog-sub text-sm"
              id="campaign-find-more-description"
            >
              Raise the target and keep searching.
            </DialogDescription>
          </div>
          <DialogClose asChild>
            <button aria-label="Close" className="c3d-close" type="button">
              <CloseGlyph />
            </button>
          </DialogClose>
        </div>
        <form onSubmit={(event) => void start(event)}>
          <div className="c3d-field">
            <label className="!text-sm" htmlFor="campaign-find-more-count">
              How many more prospects?
            </label>
            <input
              aria-describedby="campaign-find-more-count-hint"
              className="!text-base"
              id="campaign-find-more-count"
              max={MAX_FIND_MORE_COUNT}
              min={1}
              onChange={(event) => setCount(event.currentTarget.value)}
              required
              step={1}
              type="number"
              value={count}
            />
            <span
              className="c3d-find-more-hint text-xs"
              id="campaign-find-more-count-hint"
            >
              Target becomes {campaign.target + (valid ? requested : 0)}.
            </span>
          </div>
          <section aria-labelledby="campaign-find-more-areas-title">
            <h3
              className="c3d-find-more-section-title text-sm"
              id="campaign-find-more-areas-title"
            >
              <PinGlyph /> Next places
            </h3>
            {continuation?.continuingInArea ? (
              <p className="c3d-find-more-hint text-xs">
                Continue in {areaLabel(continuation.continuingInArea)} first.
              </p>
            ) : null}
            {areas.length ? (
              <ol
                className="c3d-find-more-areas text-sm"
                data-testid="find-more-next-areas"
              >
                {areas.map((area) => (
                  <li key={area}>{areaLabel(area)}</li>
                ))}
              </ol>
            ) : (
              <p className="c3d-find-more-hint text-xs">
                Continue this search in {shortAreaName(campaign.location)}.
              </p>
            )}
            {campaign.locationSelection?.countryCode === "ZA" ? (
              <a
                className="c3d-find-more-source text-xs"
                href="https://www.geonames.org/"
                rel="noreferrer"
                target="_blank"
              >
                South African place data: GeoNames · CC BY 4.0
              </a>
            ) : null}
          </section>
          <p
            className="c3d-find-more-cost text-sm"
            data-testid="find-more-cost"
          >
            {valid && continuation
              ? continuation.recommendedAdditionalBudgetUsd > 0
                ? `Up to ${formatCustomerPrice(
                    continuation.recommendedAdditionalBudgetUsd,
                  )} additional search budget for this round.`
                : "No additional search budget needed for this round."
              : valid
                ? "This campaign can no longer be continued."
                : `Choose 1 to ${MAX_FIND_MORE_COUNT.toLocaleString()} prospects.`}
          </p>
          {unavailable ? (
            <p className="c3d-find-more-error text-sm" role="status">
              {continuation.message ?? "This search cannot continue."}
            </p>
          ) : null}
          {failure ? (
            <p className="c3d-find-more-error text-sm" role="alert">
              {failure}
            </p>
          ) : null}
          <div className="c3d-dialog-actions">
            <button
              className="c3d-btn c3d-btn--outline c3d-btn--lg c3d-btn--px20 !text-sm"
              onClick={onClose}
              type="button"
            >
              Cancel
            </button>
            <button
              className="c3d-btn c3d-btn--ink c3d-btn--lg c3d-btn--px24 !text-sm"
              disabled={!valid || !continuation || unavailable || starting}
              type="submit"
            >
              <PlusGlyph /> {starting ? "Starting" : "Start"}
            </button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
