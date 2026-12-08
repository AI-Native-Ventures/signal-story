import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { liveStepChip, parseStepChips, stepChipLabel } from "./stepChips.ts";

describe("step chips on a reply (contract U7b)", () => {
  it("chips_render_in_order: up to 3 chips in the order they ran, with where and +N more", () => {
    const parsed = parseStepChips([
      ["h", "c"],
      ["colony_step", "Ran pdflatex proposal.tex", "cloud"],
      ["colony_step", "Read Acme proposal v3.docx", "cloud"],
      ["colony_step", "Edited notes.md", "cloud"],
      ["colony_step", "Looked at chart.png", "cloud"],
      ["colony_steps_more", "4"],
    ]);
    assert.deepEqual(parsed, {
      chips: [
        { label: "Ran pdflatex proposal.tex", where: "cloud" },
        { label: "Read Acme proposal v3.docx", where: "cloud" },
        { label: "Edited notes.md", where: "cloud" },
      ],
      more: 4,
    });
  });

  it("no step tags, no chips", () => {
    assert.equal(parseStepChips([["h", "c"]]), null);
    assert.equal(parseStepChips(undefined), null);
  });

  it("refuses a bad where, an empty or oversize label, and a bad more count", () => {
    const parsed = parseStepChips([
      ["colony_step", "Ran ls", "moon"],
      ["colony_step", "", "cloud"],
      ["colony_step", "x".repeat(61), "cloud"],
      ["colony_step", "Ran ls", "cloud"],
      ["colony_steps_more", "-2"],
    ]);
    assert.deepEqual(parsed, {
      chips: [{ label: "Ran ls", where: "cloud" }],
      more: 0,
    });
    assert.equal(parseStepChips([["colony_step", "Ran ls", "moon"]]), null);
  });

  it("a notice or a message with only steps_more has no chips", () => {
    assert.equal(parseStepChips([["colony_steps_more", "3"]]), null);
  });
});

describe("step labels (same rule as the harness)", () => {
  it("shell, read_file, str_replace, view_image and any other tool", () => {
    assert.equal(
      stepChipLabel("shell", { command: "pdflatex proposal.tex" }),
      "Ran pdflatex proposal.tex",
    );
    assert.equal(
      stepChipLabel("shell", {
        command: "a".repeat(80),
      }),
      `Ran ${"a".repeat(40)}`,
    );
    assert.equal(
      stepChipLabel("read_file", { path: "/Users/l/Documents/Acme.docx" }),
      "Read Acme.docx",
    );
    assert.equal(
      stepChipLabel("str_replace", { path: "notes/todo.md" }),
      "Edited todo.md",
    );
    assert.equal(
      stepChipLabel("view_image", { path: "chart.png" }),
      "Looked at chart.png",
    );
    assert.equal(stepChipLabel("send_message", {}), "send_message");
  });

  it("the mac__ prefix is the server's, not part of the label", () => {
    assert.equal(
      stepChipLabel("mac__shell", { command: "ls ~/Downloads" }),
      "Ran ls ~/Downloads",
    );
  });

  it("a chip from the scrapped Mac lending is ignored", () => {
    assert.equal(
      parseStepChips([["colony_step", "Read Acme.docx", "mac"]]),
      null,
    );
  });

  it("never longer than 60 characters, never an em dash", () => {
    const label = stepChipLabel("read_file", {
      path: `${"d".repeat(90)}.docx`,
    });
    assert.ok(label.length <= 60);
    assert.equal(label.includes(String.fromCharCode(0x2014)), false);
  });
});

describe("live chip from observer frames (board 10.5)", () => {
  const tool = (id, toolName, status, startedAt, args, channelId = "c1") => ({
    type: "tool",
    id,
    toolName,
    title: toolName,
    buzzToolName: null,
    status,
    args,
    channelId,
    startedAt,
    timestamp: startedAt,
    completedAt: status === "completed" ? startedAt : null,
  });

  it("is the newest running tool of this channel, with where it runs", () => {
    const chip = liveStepChip(
      [
        tool("a", "shell", "completed", "2026-11-28T18:00:00Z", {
          command: "ls",
        }),
        tool("b", "read_file", "executing", "2026-11-28T18:00:05Z", {
          path: "Acme.docx",
        }),
        tool(
          "c",
          "shell",
          "executing",
          "2026-11-28T18:00:09Z",
          {
            command: "other channel",
          },
          "c2",
        ),
      ],
      "c1",
    );
    assert.deepEqual(chip, { label: "Read Acme.docx", where: "cloud" });
  });

  it("none when nothing is running in this channel", () => {
    assert.equal(
      liveStepChip(
        [tool("a", "shell", "completed", "2026-11-28T18:00:00Z", {})],
        "c1",
      ),
      null,
    );
    assert.equal(liveStepChip([], "c1"), null);
  });
});
