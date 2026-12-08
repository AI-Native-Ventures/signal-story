import type { ReactNode } from "react";
import { CodeDigit } from "../../src/fields/CodeDigit.tsx";
import { FieldMessage, type PreviewState } from "../../src/fields/FieldShell.tsx";
import { NumberField } from "../../src/fields/NumberField.tsx";
import { SearchField } from "../../src/fields/SearchField.tsx";
import { SelectField } from "../../src/fields/SelectField.tsx";
import { TextArea } from "../../src/fields/TextArea.tsx";
import { TextField } from "../../src/fields/TextField.tsx";
import { PhoneField } from "../../src/fields/PhoneField.tsx";
import type { Story, StoryRef } from "../types.ts";
import { Cell, columnOffset, counted } from "./fields-kit.tsx";

// One story per approved state of each field, compared with the cell on the Component states boards
// (ui-refs/html/{admin,client,entrepreneur}/ComponentStates.html, cells marked data-cid and data-state).
// Focus, pressed and error stories compare the whole grid cell: the ring and the message sit outside the
// control's own box, and the pressed shift moves the control inside its cell. The other states compare the control.

type State = "default" | "hover" | "focus" | "pressed" | "selected" | "disabled" | "error" | "loading";
type BoardSurface = StoryRef["surface"];

const CELL_WIDTH = 159.75;
const IN_CELL: State[] = ["focus", "pressed", "error"];

type Spec = {
  cid: string;
  board: BoardSurface;
  /** Width of the control on the board. */
  width: number;
  /** Height of the grid row that holds the cell. */
  cellHeight: number;
  states: State[];
  /** The control in a state. `preview` is set for hover, focus and pressed. */
  node: (state: State, preview: PreviewState | undefined) => ReactNode;
};

const noop = () => {};

function build(spec: Spec): Story[] {
  return spec.states.map((state) => {
    const inCell = IN_CELL.includes(state);
    const preview = state === "hover" || state === "focus" || state === "pressed" ? state : undefined;
    const content = spec.node(state, preview);
    const offsetX = columnOffset(state);
    return {
      id: `fields-${spec.cid.replaceAll(".", "-")}-${state}`,
      surface: spec.board === "admin" ? "admin" : "phone",
      width: (inCell ? CELL_WIDTH : spec.width) + offsetX,
      background: "#FFFFFF",
      render: () =>
        inCell ? (
          <Cell height={spec.cellHeight} offsetX={offsetX}>
            {content}
          </Cell>
        ) : (
          <div style={{ marginLeft: offsetX }}>{content}</div>
        ),
      ref: {
        surface: spec.board,
        board: "ComponentStates",
        selector: inCell
          ? `div:has(> [data-cid="${spec.cid}"][data-state="${state}"])`
          : `[data-cid="${spec.cid}"][data-state="${state}"]`,
      },
      disabled: state === "disabled",
    } satisfies Story;
  });
}

const ALL: State[] = ["default", "hover", "focus", "pressed", "disabled", "error"];

const specs: Spec[] = [
  {
    cid: "admin.field.text",
    board: "admin",
    width: 147.75,
    cellHeight: 80,
    states: ALL,
    node: (state, preview) => (
      <TextField
        ariaLabel="Name"
        value="Kasi Coals"
        onChange={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        error={state === "error" ? "Add your name" : undefined}
      />
    ),
  },
  {
    cid: "admin.field.number",
    board: "admin",
    width: 64,
    cellHeight: 76,
    states: ALL,
    node: (state, preview) => (
      <NumberField
        ariaLabel="Value"
        value="100"
        onChange={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        error={state === "error" ? "Use numbers only" : undefined}
      />
    ),
  },
  {
    cid: "admin.field.number-wide",
    board: "admin",
    width: 120,
    cellHeight: 76,
    states: ALL,
    node: (state, preview) => (
      <NumberField
        ariaLabel="Value"
        width={120}
        value="R1,500"
        onChange={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        error={state === "error" ? "Use numbers only" : undefined}
      />
    ),
  },
  {
    cid: "admin.field.textarea",
    board: "admin",
    width: 147.75,
    cellHeight: 124,
    states: ALL,
    node: (state, preview) => (
      <TextArea
        ariaLabel="Reply"
        rows={3}
        value="Type a reply"
        onChange={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        error={state === "error" ? "Add a reply" : undefined}
      />
    ),
  },
  {
    cid: "admin.field.select",
    board: "admin",
    width: 86.53125,
    cellHeight: 74,
    states: [...ALL, "loading"],
    node: (state, preview) => (
      <SelectField
        ariaLabel="Period"
        onClick={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        loading={state === "loading"}
        error={state === "error" ? "Pick one" : undefined}
      >
        Today
      </SelectField>
    ),
  },
  {
    cid: "admin.field.search",
    board: "admin",
    width: 147.75,
    cellHeight: 50,
    states: ["default", "hover", "focus", "pressed", "disabled", "loading"],
    node: (state, preview) => (
      <SearchField
        ariaLabel="Search clients"
        placeholder="Client name"
        value={state === "loading" ? "Upholstery" : ""}
        onChange={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        loading={state === "loading"}
      />
    ),
  },
  {
    cid: "phone.field.text",
    board: "client",
    width: 147.75,
    cellHeight: 88,
    states: ALL,
    node: (state, preview) => (
      <PhoneField
        ariaLabel="Name"
        value="Kasi Coals"
        onChange={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        error={state === "error" ? "Add your name" : undefined}
      />
    ),
  },
  {
    cid: "phone.field.textarea",
    board: "client",
    width: 147.75,
    cellHeight: 132,
    states: ALL,
    node: (state, preview) => (
      <TextArea
        surface="phone"
        ariaLabel="Note"
        rows={3}
        value="Tell us more"
        onChange={counted()}
        previewState={preview}
        disabled={state === "disabled"}
        error={state === "error" ? "Add a few words" : undefined}
      />
    ),
  },
  {
    cid: "phone.field.code-digit",
    board: "client",
    width: 50,
    cellHeight: 90,
    states: ["default", "hover", "focus", "pressed", "selected", "disabled", "error"],
    node: (state, preview) => {
      const digit = (
        <CodeDigit
          ariaLabel="Digit"
          value={state === "disabled" || state === "error" ? "7" : ""}
          onChange={counted()}
          previewState={preview}
          current={state === "selected"}
          disabled={state === "disabled"}
          status={state === "error" ? "error" : "default"}
          describedBy="fields-digit-error"
        />
      );
      return state === "error" ? (
        <>
          {digit}
          <FieldMessage id="fields-digit-error">Check the code</FieldMessage>
        </>
      ) : (
        digit
      );
    },
  },
];

export const stories: Story[] = [
  ...specs.flatMap(build),
  // The confirmed box is drawn once, as a reference, on the client board.
  {
    id: "fields-phone-field-code-digit-confirmed-default",
    surface: "phone",
    width: 50,
    background: "#FFFFFF",
    render: () => <CodeDigit ariaLabel="Digit" value="4" status="confirmed" onChange={noop} />,
    ref: {
      surface: "client",
      board: "ComponentStates",
      selector: '[data-cid="phone.field.code-digit.confirmed"][data-state="default"]',
    },
  },
  // The entrepreneur Component states board draws the same text field and code box; checked once each.
  ...build({
    cid: "phone.field.text",
    board: "entrepreneur",
    width: 147.75,
    cellHeight: 88,
    states: ["default"],
    node: () => <PhoneField ariaLabel="Name" value="Kasi Coals" onChange={noop} />,
  }).map((s) => ({ ...s, id: `${s.id}-entrepreneur` })),
  ...build({
    cid: "phone.field.code-digit",
    board: "entrepreneur",
    width: 50,
    cellHeight: 90,
    states: ["default", "selected"],
    node: (state) => <CodeDigit ariaLabel="Digit" value="" onChange={noop} current={state === "selected"} />,
  }).map((s) => ({ ...s, id: `${s.id}-entrepreneur` })),
];
