import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  capMessage,
  cloudModelLabel,
  cloudSetupLabel,
  FREE_AI_BUSY_MESSAGE,
  macOffMessage,
  notCloudReadyMessage,
  settingsTitle,
  startFailureMessage,
  statusLabel,
  workingOnLabel,
} from "./placementCopy.ts";

describe("cloud agent copy", () => {
  it("switch_shows_current_home_and_status: the exact strings of the plan", () => {
    assert.equal(workingOnLabel("mac"), "Working on: This Mac");
    assert.equal(workingOnLabel("cloud"), "Working on: Cloud");
    assert.equal(statusLabel("asleep"), "Asleep");
    assert.equal(statusLabel("waking"), "Waking");
    assert.equal(statusLabel("working"), "Working");
    assert.equal(statusLabel("failed"), "Could not start");
    assert.equal(statusLabel("outOfCredit"), "Out of AI credit");
    assert.equal(statusLabel("notCloudReady"), null);
    assert.equal(statusLabel(null), null);
    assert.equal(settingsTitle("Scout"), "Where Scout works");
  });

  it("not_cloud_ready_message and the cards", () => {
    assert.equal(
      notCloudReadyMessage("Scout"),
      "Open Signal Story on your Mac once to make Scout cloud-ready.",
    );
    assert.equal(
      macOffMessage("Scout"),
      "Scout's Mac is off. Move Scout to the cloud?",
    );
    assert.equal(
      startFailureMessage("Scout"),
      "Scout could not start in the cloud.",
    );
    assert.equal(
      capMessage(2),
      "You can have 2 agents in the cloud during the beta.",
    );
  });

  it("no copy carries an em-dash", () => {
    const all = [
      workingOnLabel("cloud"),
      settingsTitle("A"),
      notCloudReadyMessage("A"),
      macOffMessage("A"),
      startFailureMessage("A"),
      capMessage(2),
      cloudSetupLabel("deepseek/deepseek-v4.1-flash"),
    ].join(" ");
    assert.equal(all.includes("—"), false);
  });

  it("names the cloud model the way the plan does", () => {
    assert.equal(
      cloudModelLabel("deepseek/deepseek-v4.1-flash"),
      "DeepSeek V4.1 Flash",
    );
    assert.equal(
      cloudSetupLabel("deepseek/deepseek-v4.1-flash"),
      "Signal Story credits · DeepSeek V4.1 Flash",
    );
    assert.equal(cloudSetupLabel(null), "Signal Story credits");
  });

  it("the free model says OpenCode comes first, never its raw id", () => {
    assert.equal(cloudModelLabel("colony-free"), "Free (OpenCode first)");
    assert.equal(cloudSetupLabel("colony-free"), "Free AI");
    assert.equal(cloudSetupLabel("colony-free").includes("colony-free"), false);
    // Paid models keep the existing label.
    assert.equal(
      cloudModelLabel("deepseek/deepseek-v4.1-flash"),
      "DeepSeek V4.1 Flash",
    );
  });

  it("a named OpenCode model reads as OpenCode and its pretty name", () => {
    assert.equal(
      cloudModelLabel("opencode/big-pickle"),
      "OpenCode · Big Pickle",
    );
    assert.equal(
      cloudModelLabel("opencode/deepseek-v4.1-flash-free"),
      "OpenCode · DeepSeek V4.1 Flash",
    );
    assert.equal(
      cloudModelLabel("opencode/mimo-v2.6-flash-free"),
      "OpenCode · MiMo V2.6 Flash",
    );
    assert.equal(
      cloudModelLabel("opencode/nemotron-3.5-super-vl-free"),
      "OpenCode · Nemotron 3.5 Super VL",
    );
    assert.equal(
      cloudModelLabel("opencode/flint-40b-free"),
      "OpenCode · Flint 40B",
    );
    // The setup line under the switch.
    assert.equal(
      cloudSetupLabel("opencode/big-pickle"),
      "Free AI · OpenCode · Big Pickle",
    );
    assert.equal(
      cloudSetupLabel("opencode/deepseek-v4.1-flash-free"),
      "Free AI · OpenCode · DeepSeek V4.1 Flash",
    );
    // Other labels stay as they were.
    assert.equal(cloudSetupLabel("colony-free"), "Free AI");
    assert.equal(
      cloudSetupLabel("deepseek/deepseek-v4.1-flash"),
      "Signal Story credits · DeepSeek V4.1 Flash",
    );
    for (const id of [
      "opencode/big-pickle",
      "opencode/deepseek-v4.1-flash-free",
      "colony-free",
    ]) {
      assert.equal(cloudModelLabel(id).includes("\u2014"), false, id);
      assert.equal(cloudSetupLabel(id).includes("\u2014"), false, id);
      assert.equal(cloudModelLabel(id).includes("opencode/"), false, id);
    }
  });

  it("OpenRouter free models keep their labels", () => {
    assert.equal(
      cloudModelLabel("poolside/laguna-s-2.1:free"),
      "Laguna S 2.1:free",
    );
  });

  it("the busy notice copy is exact and carries no em-dash", () => {
    assert.equal(FREE_AI_BUSY_MESSAGE, "Free AI is busy right now.");
    assert.equal(FREE_AI_BUSY_MESSAGE.includes("\u2014"), false);
  });
});
