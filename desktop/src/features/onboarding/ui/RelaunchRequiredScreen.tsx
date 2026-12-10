import { RecoveryScreen } from "./RecoveryScreen";

export function RelaunchRequiredScreen() {
  return (
    <RecoveryScreen
      testId="relaunch-required"
      title="Restart Signal Story to finish recovery"
      body="Your identity was updated. Signal Story needs to restart so syncing and agents run under it."
    />
  );
}
