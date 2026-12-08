import * as React from "react";

import {
  consumePendingSnapshotImport,
  subscribeSnapshotImport,
} from "@/features/agents/openSnapshotImportFromUrlEvent";
import { AgentSnapshotImportDialog } from "./AgentSnapshotImportDialog";
import { usePersonaActions } from "./usePersonaActions";

/**
 * App-level snapshot import: "Add agent" on a shared snapshot card in chat
 * opens the import dialog right where the person is, without navigating.
 */
export function RequestedSnapshotImportDialog() {
  const personas = usePersonaActions();

  const importSnapshot = React.useEffectEvent(
    ({
      fileBytes,
      fileName,
      snapshotKind,
    }: {
      fileBytes: number[];
      fileName: string;
      snapshotKind: "agent" | "team";
    }) => {
      if (snapshotKind !== "team") {
        void personas.handleImportSnapshotFile(fileBytes, fileName);
      }
    },
  );

  React.useEffect(() => {
    // Pick up an import enqueued before this component was listening.
    const pending = consumePendingSnapshotImport();
    if (pending) importSnapshot(pending);
    return subscribeSnapshotImport(importSnapshot);
  }, []);

  if (!personas.snapshotImportState) return null;
  return (
    <AgentSnapshotImportDialog
      confirmError={personas.snapshotImportConfirmError}
      isConfirming={personas.isSnapshotImportConfirming}
      onConfirm={(keepAllowlist) => {
        void personas.handleConfirmSnapshotImport(keepAllowlist);
      }}
      onOpenChange={(open) => {
        if (!open) {
          personas.closeSnapshotImportDialog();
        }
      }}
      open
      preview={personas.snapshotImportState.preview}
      result={personas.snapshotImportResult}
    />
  );
}
