import { type ReactNode, useState } from "react";
import { AgentChip } from "../../src/choices/AgentChip.tsx";
import { Checkbox } from "../../src/choices/Checkbox.tsx";
import { ChoiceCard, ChoiceCardText } from "../../src/choices/ChoiceCard.tsx";
import { ChoicePill } from "../../src/choices/ChoicePill.tsx";
import { DayTile } from "../../src/choices/DayTile.tsx";
import { DropdownTrigger } from "../../src/choices/DropdownTrigger.tsx";
import { FilterChip } from "../../src/choices/FilterChip.tsx";
import { Radio } from "../../src/choices/Radio.tsx";
import { Segmented } from "../../src/choices/Segmented.tsx";
import { Switch } from "../../src/choices/Switch.tsx";
import type { Story } from "../types.ts";
import { record } from "./choices.kit.tsx";

// Working controls with their own state, for choices.spec.ts. They have no ref: the pixel check never sees them.

function Row({ children }: { children: ReactNode }) {
  return <div style={{ display: "flex", alignItems: "center", gap: "var(--ss-space-16)", padding: "var(--ss-space-16)" }}>{children}</div>;
}

function LiveSwitch({ surface }: { surface: "admin" | "phone" }) {
  const [on, setOn] = useState(false);
  return (
    <Row>
      <Switch surface={surface} checked={on} onChange={setOn} label="Live switch" />
    </Row>
  );
}

function LiveCheckbox() {
  const [on, setOn] = useState(false);
  return (
    <Row>
      <Checkbox surface="phone" checked={on} onChange={setOn} label="Live checkbox" />
    </Row>
  );
}

function LiveChoiceCard() {
  const [on, setOn] = useState(false);
  return (
    <Row>
      <ChoiceCard selected={on} onChange={setOn}>
        <ChoiceCardText title="Live card" detail="Pick me" />
      </ChoiceCard>
    </Row>
  );
}

function LiveChoicePill({ surface = "phone" }: { surface?: "admin" | "phone" }) {
  const [on, setOn] = useState(false);
  return (
    <Row>
      <ChoicePill surface={surface} selected={on} onChange={setOn}>
        Live pill
      </ChoicePill>
    </Row>
  );
}

/** An action pill: a plain button that logs its story id when pressed, and never shows a pressed state. */
function LiveChoicePillAction() {
  return (
    <Row>
      <ChoicePill surface="admin" onPress={record("choices-live-choice-pill-action")}>
        Live action
      </ChoicePill>
    </Row>
  );
}

function LiveAgentChip() {
  const [on, setOn] = useState(false);
  return (
    <Row>
      <AgentChip agent="scout" selected={on} onChange={setOn}>
        Live agent
      </AgentChip>
    </Row>
  );
}

function LiveDayTile() {
  const [on, setOn] = useState(false);
  return (
    <Row>
      <DayTile weekday="Wed" date="9" selected={on} onChange={setOn} />
    </Row>
  );
}

function LiveFilterChip() {
  const [on, setOn] = useState(false);
  return (
    <Row>
      <FilterChip label="Live chip" count={3} selected={on} onChange={setOn} />
    </Row>
  );
}

/** A pick-one group of radios, the way a screen wires them: picking one clears the others. */
function LiveRadios() {
  const [value, setValue] = useState("a");
  return (
    <div role="radiogroup" aria-label="Live radios" style={{ display: "flex", gap: "var(--ss-space-16)", padding: "var(--ss-space-16)" }}>
      {["a", "b"].map((v) => (
        <Radio key={v} checked={value === v} onSelect={() => setValue(v)} label={`Radio ${v}`} />
      ))}
    </div>
  );
}

function LiveSegmented({ surface }: { surface: "admin" | "phone" }) {
  const [value, setValue] = useState("one");
  return (
    <div style={{ padding: "var(--ss-space-16)" }}>
      <Segmented
        surface={surface}
        label="Live segmented"
        value={value}
        onChange={setValue}
        options={[
          { value: "one", label: "One" },
          { value: "two", label: "Two", disabled: true },
          { value: "three", label: "Three" },
          { value: "four", label: "Four" },
        ]}
      />
    </div>
  );
}

function LiveDropdown() {
  const [open, setOpen] = useState(false);
  return (
    <Row>
      <DropdownTrigger open={open} onClick={() => setOpen(!open)}>
        Live menu
      </DropdownTrigger>
    </Row>
  );
}

/**
 * Controls named the three ways a screen can name them, for the label tests: text the component draws
 * (`visibleLabel`), text the screen draws and points at (`labelledBy`), and a disabled one.
 */
function LiveLabelled() {
  const [reminders, setReminders] = useState(false);
  const [agree, setAgree] = useState(false);
  const [digest, setDigest] = useState(false);
  const [locked, setLocked] = useState(false);
  const [channel, setChannel] = useState("email");
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: "var(--ss-space-16)", padding: "var(--ss-space-16)" }}>
      <Switch surface="phone" checked={reminders} onChange={setReminders} visibleLabel="Reminders" />
      <Checkbox surface="phone" id="agree-box" checked={agree} onChange={setAgree} visibleLabel="I agree" />
      <span style={{ display: "inline-flex", alignItems: "center", gap: "var(--ss-space-10)" }}>
        <Switch surface="phone" checked={digest} onChange={setDigest} labelledBy="digest-text" />
        <span id="digest-text">Weekly digest</span>
      </span>
      <Switch surface="phone" checked={locked} onChange={setLocked} visibleLabel="Locked" disabled />
      <div role="radiogroup" aria-label="Channel" style={{ display: "flex", gap: "var(--ss-space-16)" }}>
        <Radio checked={channel === "email"} onSelect={() => setChannel("email")} visibleLabel="Email" />
        <Radio checked={channel === "sms"} onSelect={() => setChannel("sms")} visibleLabel="SMS" />
      </div>
    </div>
  );
}

const story = (id: string, surface: "admin" | "phone", width: number, render: Story["render"]): Story => ({
  id,
  surface,
  width,
  background: "#FFFFFF",
  render,
});

/** A read-only switch with a click counter: the counter must stay at 0. */
function LiveSwitchReadOnly() {
  const [changes, setChanges] = useState(0);
  return (
    <Row>
      <Switch surface="admin" checked readOnly label="Read only switch" onChange={() => setChanges((n) => n + 1)} />
      <output aria-label="Changes">{changes}</output>
    </Row>
  );
}

export const liveStories: Story[] = [
  story("choices-live-switch-admin", "admin", 300, () => <LiveSwitch surface="admin" />),
  story("choices-live-switch-phone", "phone", 300, () => <LiveSwitch surface="phone" />),
  story("choices-live-switch-readonly", "admin", 300, () => <LiveSwitchReadOnly />),
  story("choices-live-checkbox", "phone", 300, () => <LiveCheckbox />),
  story("choices-live-choice-card", "phone", 350, () => <LiveChoiceCard />),
  story("choices-live-agent-chip", "admin", 300, () => <LiveAgentChip />),
  story("choices-live-choice-pill", "phone", 300, () => <LiveChoicePill />),
  story("choices-live-choice-pill-admin", "admin", 300, () => <LiveChoicePill surface="admin" />),
  story("choices-live-choice-pill-action", "admin", 300, () => <LiveChoicePillAction />),
  story("choices-live-labelled", "phone", 350, () => <LiveLabelled />),
  story("choices-live-day-tile", "phone", 300, () => <LiveDayTile />),
  story("choices-live-filter-chip", "admin", 300, () => <LiveFilterChip />),
  story("choices-live-radios", "phone", 300, () => <LiveRadios />),
  story("choices-live-segmented-admin", "admin", 500, () => <LiveSegmented surface="admin" />),
  story("choices-live-segmented-phone", "phone", 350, () => <LiveSegmented surface="phone" />),
  story("choices-live-dropdown", "admin", 300, () => <LiveDropdown />),
];
