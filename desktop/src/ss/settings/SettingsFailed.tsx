import {
  Button,
  Notice,
  SettingsLayout,
  type SettingsSectionId,
} from "@signal-story/ui";

/** A Settings page that could not load (or is loading): the Settings frame with one plain line, and Try again. */
export function SettingsFailed({
  active,
  heading,
  message,
  retryLabel,
  onRetry,
}: {
  active: SettingsSectionId;
  heading: string;
  message: string;
  retryLabel: string;
  onRetry?: () => void;
}) {
  return (
    <SettingsLayout active={active} heading={heading}>
      <Notice surface="admin" tone="danger" layout="row">
        <span>{message}</span>
        {onRetry ? (
          <Button size="admin-34" variant="secondary" onClick={onRetry}>
            {retryLabel}
          </Button>
        ) : null}
      </Notice>
    </SettingsLayout>
  );
}

/** A Settings page that is loading. */
export function SettingsLoading({
  active,
  heading,
  label,
}: {
  active: SettingsSectionId;
  heading: string;
  label: string;
}) {
  return (
    <SettingsLayout active={active} heading={heading}>
      <p role="status">{label}</p>
    </SettingsLayout>
  );
}
