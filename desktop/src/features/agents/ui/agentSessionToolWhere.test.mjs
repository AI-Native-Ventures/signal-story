import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { toolStepWhere } from "./agentSessionToolCatalog.ts";
import { getActivityHeadline } from "./agentSessionTranscriptPresentation.ts";

const item = (toolName, extra = {}) => ({
  id: "t1",
  type: "tool",
  renderClass: "shell",
  descriptor: null,
  title: toolName,
  toolName,
  buzzToolName: null,
  status: "completed",
  args: {},
  result: "",
  isError: false,
  timestamp: "2026-11-28T18:00:00Z",
  startedAt: "2026-11-28T18:00:00Z",
  completedAt: "2026-11-28T18:00:01Z",
  ...extra,
});

describe("tool step location", () => {
  it("a cloud agent's step reads in the cloud", () => {
    assert.equal(toolStepWhere({ cloud: true }), "in the cloud");
  });

  it("an agent on the Mac gets no location", () => {
    assert.equal(toolStepWhere({ cloud: false }), null);
  });

  it("the headline carries the location after the plain label", () => {
    assert.equal(
      getActivityHeadline(item("shell"), { cloud: true }),
      "Running a command in the cloud",
    );
    assert.equal(
      getActivityHeadline(item("shell"), { cloud: false }),
      "Running a command",
    );
    assert.equal(getActivityHeadline(item("shell")), "Running a command");
  });
});
