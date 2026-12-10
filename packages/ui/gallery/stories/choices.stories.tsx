import { AgentChip } from "../../src/choices/AgentChip.tsx";
import { Checkbox } from "../../src/choices/Checkbox.tsx";
import { ChoiceCard, ChoiceCardText } from "../../src/choices/ChoiceCard.tsx";
import { ChoiceError } from "../../src/choices/ChoiceError.tsx";
import { ChoicePill } from "../../src/choices/ChoicePill.tsx";
import { DayTile } from "../../src/choices/DayTile.tsx";
import { Icon } from "../../src/icons/Icon.tsx";
import { DropdownTrigger } from "../../src/choices/DropdownTrigger.tsx";
import { FilterChip } from "../../src/choices/FilterChip.tsx";
import { MonthGrid, MonthTile } from "../../src/choices/MonthTile.tsx";
import { Radio, RadioMark } from "../../src/choices/Radio.tsx";
import { Segmented } from "../../src/choices/Segmented.tsx";
import { Switch } from "../../src/choices/Switch.tsx";
import type { Story } from "../types.ts";
import { type CellState, cellStory, forced, record, variantStory } from "./choices.kit.tsx";
import { BrandOption, PlanBody, PriceTag } from "./choices.content.tsx";
import { liveStories } from "./choices.live.tsx";

// Component states: one story per approved state, each compared with its cell on the Component states board
// of its surface (admin, client; entrepreneur for the pill and the day tile, which only that board draws).
// Same content as the board cell. Cell heights are the board's row heights.

const MESSAGE = (id: string, text: string) => <ChoiceError id={id}>{text}</ChoiceError>;

const SWITCH_STATES: CellState[] = ["default", "hover", "focus", "pressed", "selected", "disabled"];
const TICK_STATES: CellState[] = ["default", "hover", "focus", "pressed", "selected", "disabled", "error"];
const OPTION_STATES: CellState[] = ["default", "hover", "focus", "pressed", "selected", "disabled"];

const switchStates = (surface: "admin" | "phone", board: "admin" | "client", height: number): Story[] =>
  SWITCH_STATES.map((state) =>
    cellStory({
      id: `choices-switch-${surface}-${state}`,
      surface,
      board,
      cid: `${surface}.switch`,
      state,
      height,
      render: () => (
        <Switch
          surface={surface}
          checked={state === "selected"}
          onChange={record(`choices-switch-${surface}-${state}`)}
          label="On or off"
          disabled={state === "disabled"}
          forcedState={forced(state)}
        />
      ),
    }),
  );

const checkboxStates = (surface: "admin" | "phone", board: "admin" | "client", height: number): Story[] =>
  TICK_STATES.map((state) => {
    const id = `choices-checkbox-${surface}-${state}`;
    return cellStory({
      id,
      surface,
      board,
      cid: `${surface}.checkbox`,
      state,
      height,
      render: () => (
        <>
          <Checkbox
            surface={surface}
            checked={state === "selected"}
            onChange={record(id)}
            label="Select"
            disabled={state === "disabled"}
            invalid={state === "error"}
            describedBy={state === "error" ? `${id}-message` : undefined}
            forcedState={forced(state)}
          />
          {state === "error" ? MESSAGE(`${id}-message`, "Tick to go on") : null}
        </>
      ),
    });
  });

const radioStates = (): Story[] =>
  TICK_STATES.map((state) => {
    const id = `choices-radio-phone-${state}`;
    return cellStory({
      id,
      surface: "phone",
      board: "client",
      cid: "phone.radio",
      state,
      height: 58,
      render: () => (
        <>
          <Radio
            checked={state === "selected"}
            onSelect={record(id)}
            label="Monthly"
            disabled={state === "disabled"}
            invalid={state === "error"}
            describedBy={state === "error" ? `${id}-message` : undefined}
            forcedState={forced(state)}
          />
          {state === "error" ? MESSAGE(`${id}-message`, "Pick one") : null}
        </>
      ),
    });
  });

const choiceCardStates = (): Story[] =>
  TICK_STATES.map((state) => {
    const id = `choices-choice-card-phone-${state}`;
    return cellStory({
      id,
      surface: "phone",
      board: "client",
      cid: "phone.choice-card",
      state,
      height: 108,
      render: () => (
        <>
          <ChoiceCard
            selected={state === "selected"}
            onChange={record(id)}
            disabled={state === "disabled"}
            invalid={state === "error"}
            describedBy={state === "error" ? `${id}-message` : undefined}
            forcedState={forced(state)}
          >
            <ChoiceCardText title="Monthly" detail="R300" />
          </ChoiceCard>
          {state === "error" ? MESSAGE(`${id}-message`, "Pick one") : null}
        </>
      ),
    });
  });

const choicePillStates = (surface: "admin" | "phone", board: "admin" | "entrepreneur", height: number): Story[] =>
  TICK_STATES.map((state) => {
    const id = `choices-choice-pill-${surface}-${state}`;
    return cellStory({
      id,
      surface,
      board,
      cid: `${surface}.choice-pill`,
      state,
      height,
      render: () => (
        <>
          <ChoicePill
            surface={surface}
            selected={state === "selected"}
            onChange={record(id)}
            disabled={state === "disabled"}
            invalid={state === "error"}
            describedBy={state === "error" ? `${id}-message` : undefined}
            forcedState={forced(state)}
          >
            {surface === "admin" ? "Ask first" : "Mon"}
          </ChoicePill>
          {state === "error" ? MESSAGE(`${id}-message`, surface === "admin" ? "Pick one" : "Pick a day") : null}
        </>
      ),
    });
  });

const dayTileStates = (): Story[] =>
  TICK_STATES.map((state) => {
    const id = `choices-day-tile-phone-${state}`;
    return cellStory({
      id,
      surface: "phone",
      board: "entrepreneur",
      cid: "phone.day-tile",
      state,
      height: 100,
      render: () => (
        <>
          <DayTile
            weekday="Wed"
            date="9"
            selected={state === "selected"}
            onChange={record(id)}
            disabled={state === "disabled"}
            invalid={state === "error"}
            describedBy={state === "error" ? `${id}-message` : undefined}
            forcedState={forced(state)}
          />
          {state === "error" ? MESSAGE(`${id}-message`, "Pick a day") : null}
        </>
      ),
    });
  });

/** A segmented cell holds a two-option control: the drawn option first, its neighbour (picked) second. */
const segmentedStates = (surface: "admin" | "phone", board: "admin" | "client", height: number): Story[] =>
  OPTION_STATES.map((state) => {
    const id = `choices-segmented-${surface}-${state}`;
    const [first, second] = surface === "admin" ? ["Alone", "Ask first"] : ["Website", "Posts"];
    return cellStory({
      id,
      surface,
      board,
      cid: `${surface}.segmented-option`,
      state,
      height,
      nested: true,
      render: () => (
        <Segmented
          surface={surface}
          label="Show"
          stretch
          value={state === "selected" ? "first" : "second"}
          onChange={record(id)}
          disabled={state === "disabled"}
          options={[
            { value: "first", label: first, forcedState: forced(state) },
            { value: "second", label: second },
          ]}
        />
      ),
    });
  });

const filterChipStates = (): Story[] =>
  OPTION_STATES.map((state) => {
    const id = `choices-filter-chip-admin-${state}`;
    return cellStory({
      id,
      surface: "admin",
      board: "admin",
      cid: "admin.filter-chip",
      state,
      height: 48,
      render: () => (
        <FilterChip
          label="Today"
          count={5}
          selected={state === "selected"}
          onChange={record(id)}
          disabled={state === "disabled"}
          forcedState={forced(state)}
        />
      ),
    });
  });

const dropdownStates = (): Story[] =>
  (["default", "hover", "focus", "pressed", "disabled", "error", "loading"] as CellState[]).map((state) => {
    const id = `choices-dropdown-trigger-admin-${state}`;
    return cellStory({
      id,
      surface: "admin",
      board: "admin",
      cid: "admin.field.select",
      state,
      height: 74,
      render: () => (
        <>
          <DropdownTrigger
            onClick={record(id)}
            disabled={state === "disabled"}
            loading={state === "loading"}
            invalid={state === "error"}
            describedBy={state === "error" ? `${id}-message` : undefined}
            forcedState={forced(state)}
          >
            Today
          </DropdownTrigger>
          {state === "error" ? MESSAGE(`${id}-message`, "Pick one") : null}
        </>
      ),
    });
  });

// admin.switch.disabled-on: the extra reference row, the disabled switch drawn on. The corrected board draws the knob ring
// in #8A8A94 here too (owner decision, tokens, R3), so this story has its own pixel ref like every other state.
const disabledOn: Story = cellStory({
  id: "choices-switch-admin-disabled-on",
  surface: "admin",
  board: "admin",
  cid: "admin.switch.disabled-on",
  state: "disabled",
  height: 36,
  render: () => (
    <Switch surface="admin" checked onChange={record("choices-switch-admin-disabled-on")} label="On or off" disabled />
  ),
});

// Variants: the controls as real screens draw them, each compared with that element on a board.
const noop = () => {};

const AGENT_RULES_TRACK =
  'div[style*="padding: 3px"][style*="border-radius: 10px"][style*="background: #F4F4F6"]';

const variants: Story[] = [
  variantStory({
    id: "choices-segmented-admin-three-first",
    surface: "admin",
    board: "admin",
    page: "AgentRules",
    selector: AGENT_RULES_TRACK,
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <Segmented
        surface="admin"
        label="How it works"
        value="alone"
        onChange={noop}
        options={[
          { value: "alone", label: "Alone" },
          { value: "ask", label: "Ask first" },
          { value: "never", label: "Never" },
        ]}
      />
    ),
  }),
  variantStory({
    id: "choices-segmented-admin-three-middle",
    surface: "admin",
    board: "admin",
    page: "AgentRules",
    selector: AGENT_RULES_TRACK,
    nth: 3,
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <Segmented
        surface="admin"
        label="How it works"
        value="ask"
        onChange={noop}
        options={[
          { value: "alone", label: "Alone" },
          { value: "ask", label: "Ask first" },
          { value: "never", label: "Never" },
        ]}
      />
    ),
  }),
  variantStory({
    id: "choices-segmented-admin-four",
    surface: "admin",
    board: "admin",
    page: "Payments",
    selector: AGENT_RULES_TRACK,
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <Segmented
        surface="admin"
        label="Range"
        value="12"
        onChange={noop}
        options={[
          { value: "12", label: "12 months" },
          { value: "year", label: "This year" },
          { value: "last", label: "Last year" },
          { value: "all", label: "All time" },
        ]}
      />
    ),
  }),
  variantStory({
    id: "choices-segmented-phone-two",
    surface: "phone",
    board: "client",
    page: "Posts",
    selector: 'div[style*="padding: 4px"][style*="border-radius: 14px"][style*="background: #F4F4F6"]',
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <Segmented
        surface="phone"
        label="Show"
        value="posts"
        onChange={noop}
        options={[
          { value: "website", label: "My website" },
          { value: "posts", label: "My 7 posts" },
        ]}
      />
    ),
  }),
  // The active chip carries the approved 1px ink border (corrected board, same as the Component states cell), so it is as
  // wide as the idle chip beside it would be with the same text.
  variantStory({
    id: "choices-filter-chip-admin-active",
    surface: "admin",
    board: "admin",
    page: "AgentWork",
    selector: 'a[style*="border-radius: 18px"]',
    nth: 0,
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => <FilterChip label="Today" count={5} selected onChange={noop} />,
  }),
  variantStory({
    id: "choices-filter-chip-admin-idle",
    surface: "admin",
    board: "admin",
    page: "AgentWork",
    selector: 'a[style*="border-radius: 18px"]',
    nth: 1,
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => <FilterChip label="Held back" count={1} selected={false} onChange={noop} />,
  }),
  variantStory({
    id: "choices-dropdown-trigger-admin-date",
    surface: "admin",
    board: "admin",
    page: "Agents",
    selector: 'a[style*="border-radius: 10px"][style*="height: 36px"]',
    width: 600,
    fit: true,
    background: "#FAFAFB",
    render: () => <DropdownTrigger onClick={noop}>Today</DropdownTrigger>,
  }),
  variantStory({
    id: "choices-dropdown-trigger-admin-sort",
    surface: "admin",
    board: "admin",
    page: "Batch",
    selector: 'a[style*="border-radius: 10px"][style*="height: 36px"]',
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => <DropdownTrigger onClick={noop}>Sort: best fit</DropdownTrigger>,
  }),
  variantStory({
    id: "choices-switch-admin-off",
    surface: "admin",
    board: "admin",
    page: "AgentsControl",
    selector: '[style*="width: 40px"][style*="height: 24px"][style*="background: #C9C9D1"]',
    width: 40,
    background: "#FFFFFF",
    render: () => <Switch surface="admin" checked={false} onChange={noop} label="Keeps going" />,
  }),
  variantStory({
    id: "choices-switch-admin-on",
    surface: "admin",
    board: "admin",
    page: "Agent",
    selector: '[style*="width: 40px"][style*="height: 24px"]',
    width: 40,
    background: "#FFFFFF",
    render: () => <Switch surface="admin" checked onChange={noop} label="Working" />,
  }),
  variantStory({
    id: "choices-switch-phone-off",
    surface: "phone",
    board: "client",
    page: "Notices",
    selector: '[style*="width: 52px"][style*="background: #C9C9D1"]',
    width: 52,
    background: "#FFFFFF",
    render: () => <Switch surface="phone" checked={false} onChange={noop} label="Reminders" />,
  }),
  variantStory({
    id: "choices-switch-phone-on",
    surface: "phone",
    board: "client",
    page: "Notices",
    selector: '[style*="width: 52px"][style*="height: 32px"]',
    width: 52,
    background: "#FFFFFF",
    render: () => <Switch surface="phone" checked onChange={noop} label="Reminders" />,
  }),
  variantStory({
    id: "choices-checkbox-admin-unchecked",
    surface: "admin",
    board: "admin",
    page: "Campaign",
    selector: '[style*="width: 20px"][style*="border: 1.5px solid #8A8A94"]',
    width: 20,
    background: "#FFFFFF",
    render: () => <Checkbox surface="admin" checked={false} onChange={noop} label="Select" />,
  }),
  variantStory({
    id: "choices-checkbox-phone-checked",
    surface: "phone",
    board: "client",
    page: "Pay",
    selector: '[style*="width: 28px"][style*="height: 28px"]',
    width: 28,
    background: "#FFFFFF",
    render: () => <Checkbox surface="phone" checked onChange={noop} label="I agree" />,
  }),
  variantStory({
    id: "choices-radio-mark-selected",
    surface: "phone",
    board: "client",
    page: "Cancel",
    selector: 'span[style*="width: 22px"][style*="border: 2px solid #0B0B0E"]',
    width: 22,
    background: "#FFF1E7",
    render: () => <RadioMark checked />,
  }),
  variantStory({
    id: "choices-radio-mark-unselected",
    surface: "phone",
    board: "client",
    page: "Cancel",
    selector: 'span[style*="width: 22px"][style*="border: 2px solid #8A8A94"]',
    width: 22,
    background: "#FFFFFF",
    render: () => <RadioMark checked={false} />,
  }),
  variantStory({
    id: "choices-choice-card-selected",
    surface: "phone",
    board: "client",
    page: "Cancel",
    selector: "button[aria-pressed]",
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard selected onChange={noop}>
        <ChoiceCardText title="Keep my plan" detail="Nothing changes" />
      </ChoiceCard>
    ),
  }),
  variantStory({
    id: "choices-choice-card-with-price",
    surface: "phone",
    board: "client",
    page: "Cancel",
    selector: "button[aria-pressed]",
    nth: 1,
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard selected={false} onChange={noop}>
        <ChoiceCardText title="Buy my website" detail="Once off. It is yours to keep." />
        <PriceTag>R5,000</PriceTag>
      </ChoiceCard>
    ),
  }),
  variantStory({
    id: "choices-choice-card-compact-selected",
    surface: "phone",
    board: "client",
    page: "Plans",
    selector: "button[aria-pressed]",
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard variant="compact" selected onChange={noop}>
        <PlanBody
          selected
          title="Website and 3 posts a week"
          price="R500"
          lines={["Your new website, kept online", "3 posts a week, ready to post", "Small changes any time"]}
        />
      </ChoiceCard>
    ),
  }),
  variantStory({
    id: "choices-choice-card-compact-unselected",
    surface: "phone",
    board: "client",
    page: "Plans",
    selector: "button[aria-pressed]",
    nth: 1,
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard variant="compact" selected={false} onChange={noop}>
        <PlanBody
          selected={false}
          title="Website, daily posts and a rebrand"
          price="R1,500"
          lines={["Everything in the R500 plan", "A post every day", "New logo and brand look"]}
        />
      </ChoiceCard>
    ),
  }),
  // The New channel board's agent chips: a picked one (2px ink ring) and an idle one (hairline ring).
  variantStory({
    id: "choices-agent-chip-admin-picked",
    surface: "admin",
    board: "admin",
    page: "ChannelNew",
    selector: 'span[style*="border: 2px solid #0B0B0E"][style*="border-radius: 20px"]',
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <AgentChip agent="designer" selected onChange={noop}>
        Designer
      </AgentChip>
    ),
  }),
  variantStory({
    id: "choices-agent-chip-admin-idle",
    surface: "admin",
    board: "admin",
    page: "ChannelNew",
    selector: 'span[style*="border: 1px solid #E2E2E7"][style*="border-radius: 20px"]',
    width: 600,
    fit: true,
    background: "#FFFFFF",
    interactive: true,
    render: () => (
      <AgentChip agent="bookkeeper" selected={false} onChange={noop}>
        Bookkeeper
      </AgentChip>
    ),
  }),
  variantStory({
    id: "choices-choice-pill-admin-picked",
    surface: "admin",
    board: "admin",
    page: "AgentsControl",
    selector: 'button[style*="border-radius: 19px"]',
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <ChoicePill surface="admin" selected onChange={noop}>
        Pauses and tells me
      </ChoicePill>
    ),
  }),
  variantStory({
    id: "choices-choice-pill-admin-idle",
    surface: "admin",
    board: "admin",
    page: "AgentsControl",
    selector: 'button[style*="border-radius: 19px"]',
    nth: 1,
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <ChoicePill surface="admin" selected={false} onChange={noop}>
        Keeps going
      </ChoicePill>
    ),
  }),
  // An action pill ("Add a type"): drawn as an idle pill, but a plain button with no aria-pressed.
  variantStory({
    id: "choices-choice-pill-admin-action",
    surface: "admin",
    board: "admin",
    page: "NewCampaign",
    selector: 'button:text-is("Add a type")',
    width: 600,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <ChoicePill surface="admin" onPress={noop}>
        Add a type
      </ChoicePill>
    ),
  }),
  variantStory({
    id: "choices-choice-pill-phone-picked",
    surface: "phone",
    board: "entrepreneur",
    page: "ApplyForm",
    selector: 'button[style*="border-radius: 22px"]',
    width: 350,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <ChoicePill surface="phone" selected onChange={noop}>
        English
      </ChoicePill>
    ),
  }),
  variantStory({
    id: "choices-choice-pill-phone-idle",
    surface: "phone",
    board: "entrepreneur",
    page: "ApplyForm",
    selector: 'button[style*="border-radius: 22px"]',
    nth: 2,
    width: 350,
    fit: true,
    background: "#FFFFFF",
    render: () => (
      <ChoicePill surface="phone" selected={false} onChange={noop}>
        Sotho
      </ChoicePill>
    ),
  }),
  variantStory({
    id: "choices-choice-pill-phone-fill-picked",
    surface: "phone",
    board: "entrepreneur",
    page: "Break",
    selector: 'button[style*="border-radius: 22px"]',
    nth: 1,
    width: 171,
    background: "#FFFFFF",
    render: () => (
      <ChoicePill surface="phone" selected fill onChange={noop}>
        2 weeks
      </ChoicePill>
    ),
  }),
  variantStory({
    id: "choices-choice-pill-phone-fill-idle",
    surface: "phone",
    board: "entrepreneur",
    page: "Break",
    selector: 'button[style*="border-radius: 22px"]',
    width: 171,
    background: "#FFFFFF",
    render: () => (
      <ChoicePill surface="phone" selected={false} fill onChange={noop}>
        1 week
      </ChoicePill>
    ),
  }),
  // entrepreneur/CallBackPick: the whole day row. The five tiles share the 350 px row by flex (flex 1), so each
  // tile's width comes from the same rule as on the board (picked tile 2px border, the others 1.5px), not from a
  // pinned number. The fifth tile draws a calendar icon in its date line.
  variantStory({
    id: "choices-day-tile-phone-fill-row",
    surface: "phone",
    board: "entrepreneur",
    page: "CallBackPick",
    selector: 'div:has(> button[style*="height: 64px"])',
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <div style={{ display: "flex", gap: "var(--ss-space-8)", width: "100%" }}>
        <DayTile weekday="Today" date="8" selected fill onChange={noop} />
        <DayTile weekday="Wed" date="9" selected={false} fill onChange={noop} />
        <DayTile weekday="Thu" date="10" selected={false} fill onChange={noop} />
        <DayTile weekday="Fri" date="11" selected={false} fill onChange={noop} />
        <DayTile weekday="Other" date={<Icon name="calendar" size={20} />} selected={false} fill onChange={noop} />
      </div>
    ),
  }),
  // client/Plans: the optional extra under the plan cards.
  variantStory({
    id: "choices-choice-card-addon",
    surface: "phone",
    board: "client",
    page: "Plans",
    selector: 'button[style*="dashed"]',
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard variant="addon" selected={false} onChange={noop}>
        <ChoiceCardText title="Too busy? We post for you" detail="R500 a month more" />
      </ChoiceCard>
    ),
  }),
  // client/BrandPick: logo options in compact cards (artwork block, then the name).
  variantStory({
    id: "choices-choice-card-compact-brand-selected",
    surface: "phone",
    board: "client",
    page: "BrandPick",
    selector: "button[aria-pressed]",
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard variant="compact" selected onChange={noop}>
        <BrandOption
          background="#1C1917"
          color="#F5B84A"
          name="KASI COALS"
          tagline="SHISA NYAMA"
          title="Option A, your pick"
        />
      </ChoiceCard>
    ),
  }),
  variantStory({
    id: "choices-choice-card-compact-brand-unselected",
    surface: "phone",
    board: "client",
    page: "BrandPick",
    selector: "button[aria-pressed]",
    nth: 2,
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard variant="compact" selected={false} onChange={noop}>
        <BrandOption
          background="#FFF7ED"
          color="#1C1917"
          name="KASI COALS"
          lettering="large"
          tagline="BUTCHERY AND BRAAI"
          title="Option C"
        />
      </ChoiceCard>
    ),
  }),
  variantStory({
    id: "choices-choice-card-compact-brand-spaced",
    surface: "phone",
    board: "client",
    page: "BrandPick",
    selector: "button[aria-pressed]",
    nth: 1,
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <ChoiceCard variant="compact" selected={false} onChange={noop}>
        <BrandOption
          background="var(--ss-color-mock-site-orange)"
          color="var(--ss-color-mock-site-cream)"
          name="KASI COALS"
          lettering="spaced"
          tagline="TEMBISA"
          title="Option B"
        />
      </ChoiceCard>
    ),
  }),
  // admin/Leads: the same track as AgentRules, 16 px option padding, stretched to the 50 px search row.
  variantStory({
    id: "choices-segmented-admin-leads",
    surface: "admin",
    board: "admin",
    page: "Leads",
    selector: AGENT_RULES_TRACK,
    width: 600,
    fit: true,
    stretchTo: 50,
    background: "#FFFFFF",
    render: () => (
      <Segmented
        surface="admin"
        label="Show"
        wide
        value="businesses"
        onChange={noop}
        options={[
          { value: "businesses", label: "Businesses" },
          { value: "people", label: "People" },
        ]}
      />
    ),
  }),
];

// ---- Coverage C1: month tiles and pill filters with a count ----

// client/Months: tiles share four columns of the 350 px body ((350 - 3 x 8) / 4 = 81.5), so one tile is 81.5 wide on any platform.
const MONTH_TILE_WIDTH = 81.5;
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTH_TILES = 'div[style*="repeat(4"] > a';
const MONTH_YEAR = 'div:has(> span + div[style*="repeat(4"])';

const monthStories: Story[] = [
  variantStory({
    id: "choices-month-tile-default",
    surface: "phone",
    interactive: true,
    board: "client",
    page: "Months",
    selector: MONTH_TILES,
    width: MONTH_TILE_WIDTH,
    background: "#FFFFFF",
    render: () => <MonthTile label="Jan" href="#jan" />,
  }),
  variantStory({
    id: "choices-month-tile-selected",
    surface: "phone",
    interactive: true,
    board: "client",
    page: "Months",
    selector: MONTH_TILES,
    nth: 11,
    width: MONTH_TILE_WIDTH,
    background: "#FFFFFF",
    render: () => <MonthTile label="Dec" href="#dec" selected />,
  }),
  variantStory({
    id: "choices-month-tile-unavailable",
    surface: "phone",
    board: "client",
    page: "Months",
    selector: 'div[style*="repeat(4"] > span',
    width: MONTH_TILE_WIDTH,
    background: "#FFFFFF",
    render: () => <MonthTile label="Jan" href="#jan" unavailable />,
  }),
  // The year blocks: heading, then twelve months, the current one selected (2026) or the first eight unavailable (2025).
  variantStory({
    id: "choices-month-grid-current-year",
    surface: "phone",
    interactive: true,
    board: "client",
    page: "Months",
    selector: MONTH_YEAR,
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <div style={{ width: "100%" }}>
        <MonthGrid year="2026">
          {MONTHS.map((m) => (
            <MonthTile key={m} label={m} href={`#${m}`} selected={m === "Dec"} />
          ))}
        </MonthGrid>
      </div>
    ),
  }),
  variantStory({
    id: "choices-month-grid-joined-year",
    surface: "phone",
    interactive: true,
    board: "client",
    page: "Months",
    selector: MONTH_YEAR,
    nth: 1,
    width: 350,
    background: "#FFFFFF",
    render: () => (
      <div style={{ width: "100%" }}>
        <MonthGrid year="2025">
          {MONTHS.map((m, i) => (
            <MonthTile key={m} label={m} href={`#${m}`} unavailable={i < 8} />
          ))}
        </MonthGrid>
      </div>
    ),
  }),
];

// admin/Messages: the filter row. The board draws them as links (`href="#"`), the library as toggle buttons: same pills.
const MESSAGES_CHIP = 'a[style*="border-radius: 18px"]';

const chipStories: Story[] = [
  variantStory({
    id: "choices-filter-chip-count-idle",
    surface: "admin",
    board: "admin",
    page: "Messages",
    selector: MESSAGES_CHIP,
    width: 600,
    fit: true,
    background: "#FAFAFB",
    render: () => <FilterChip label="Needs you" count={2} selected={false} onChange={noop} />,
  }),
  variantStory({
    id: "choices-filter-chip-count-two-digits",
    surface: "admin",
    board: "admin",
    page: "Messages",
    selector: MESSAGES_CHIP,
    nth: 1,
    width: 600,
    fit: true,
    background: "#FAFAFB",
    render: () => <FilterChip label="Agents answering" count={14} selected={false} onChange={noop} />,
  }),
  variantStory({
    id: "choices-filter-chip-count-on",
    surface: "admin",
    board: "admin",
    page: "Messages",
    selector: MESSAGES_CHIP,
    nth: 2,
    width: 600,
    fit: true,
    background: "#FAFAFB",
    render: () => <FilterChip label="With entrepreneurs" count={5} selected onChange={noop} />,
  }),
  // The whole row: pills with an 8 px gap, wrapping inside the 1144 px page column (1440 - 232 nav - 2 x 32 padding).
  variantStory({
    id: "choices-filter-chip-count-row",
    surface: "admin",
    board: "admin",
    page: "Messages",
    selector: `div:has(> ${MESSAGES_CHIP})`,
    width: 1144,
    background: "#FAFAFB",
    render: () => (
      <div role="group" aria-label="Filter" style={{ display: "flex", flexWrap: "wrap", gap: "var(--ss-space-8)", width: "100%" }}>
        <FilterChip label="Needs you" count={2} selected={false} onChange={noop} />
        <FilterChip label="Agents answering" count={14} selected={false} onChange={noop} />
        <FilterChip label="With entrepreneurs" count={5} selected onChange={noop} />
        <FilterChip label="Quiet" count={31} selected={false} onChange={noop} />
      </div>
    ),
  }),
];

export const stories: Story[] = [
  ...monthStories,
  ...chipStories,
  ...switchStates("admin", "admin", 36),
  disabledOn,
  ...switchStates("phone", "client", 44),
  ...checkboxStates("admin", "admin", 56),
  ...checkboxStates("phone", "client", 64),
  ...radioStates(),
  ...choiceCardStates(),
  ...choicePillStates("admin", "admin", 74),
  ...choicePillStates("phone", "entrepreneur", 80),
  ...dayTileStates(),
  ...segmentedStates("admin", "admin", 50),
  ...segmentedStates("phone", "client", 60),
  ...filterChipStates(),
  ...dropdownStates(),
  ...variants,
  ...liveStories,
];
