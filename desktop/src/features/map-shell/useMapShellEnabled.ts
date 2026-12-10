/**
 * The Colony map shell was removed in the first cut. Discovery screens still
 * ask whether it is on, so this stays as a constant `false` until Phase 2
 * drops the question from those screens.
 */
export function useMapShellEnabled(): boolean {
  return false;
}
