import { type JSX, useState } from "react";
import { ChatInput } from "../../src/fields/ChatInput.tsx";
import { NumberField } from "../../src/fields/NumberField.tsx";
import { OtpField } from "../../src/fields/OtpField.tsx";
import { PhoneField } from "../../src/fields/PhoneField.tsx";
import { SearchField } from "../../src/fields/SearchField.tsx";
import { TextArea } from "../../src/fields/TextArea.tsx";
import { TextField } from "../../src/fields/TextField.tsx";
import type { Story } from "../types.ts";
import { Live, counted } from "./fields-kit.tsx";

// Variant stories: each field as the corrected boards draw it, content copied from the board element.
// Live stories (no ref): controlled fields with room for the focus ring, used by the focus test and
// by test/fields.spec.ts.

const noop = () => {};
const WHITE = "#FFFFFF";

const variants: Story[] = [
  {
    id: "fields-admin-text-labelled",
    surface: "admin",
    width: 374,
    background: WHITE,
    render: () => <TextField label="Your name" value="Naledi M." onChange={noop} />,
    ref: { surface: "admin", board: "Accept", selector: "div:has(> #ac1)" },
  },
  {
    id: "fields-admin-text-placeholder",
    surface: "admin",
    width: 374,
    background: WHITE,
    render: () => <TextField ariaLabel="Cell number" value="" placeholder="082 000 0000" onChange={noop} />,
    ref: { surface: "admin", board: "Accept", selector: "#ac2" },
  },
  {
    id: "fields-admin-number-64",
    surface: "admin",
    width: 64,
    background: WHITE,
    render: () => <NumberField ariaLabel="Value" value="5" onChange={noop} />,
    ref: { surface: "admin", board: "AgentRules", selector: 'input[aria-label="Value"]' },
  },
  {
    id: "fields-admin-number-120",
    surface: "admin",
    width: 120,
    background: WHITE,
    render: () => <NumberField ariaLabel="Value" width={120} value="R1,500" onChange={noop} />,
    ref: { surface: "admin", board: "Settings", selector: 'input[value="R1,500"]' },
  },
  {
    id: "fields-admin-textarea-labelled",
    surface: "admin",
    width: 670,
    background: WHITE,
    render: () => (
      <TextArea label="Note" rows={2} value="" placeholder="Call note, or anything worth keeping" onChange={noop} />
    ),
    ref: { surface: "admin", board: "Lead", selector: "div:has(> #nt)" },
  },
  // The two 36 high search looks. The Clients box is `flex: 1 1 240` in a wrapping row, so its width depends on the text of the
  // controls beside it (780.7 on macOS); the ref pins the board box to the story width, so both sides agree on every platform.
  {
    id: "fields-admin-search-fill",
    surface: "admin",
    width: 780,
    background: WHITE,
    render: () => (
      <SearchField ariaLabel="Search clients" value="" placeholder="Client name or number" onChange={noop} />
    ),
    ref: {
      surface: "admin",
      board: "Clients",
      selector: 'label:has(input[aria-label="Search clients"])',
      pinWidth: true,
    },
  },
  {
    id: "fields-admin-search-fixed",
    surface: "admin",
    width: 200,
    background: WHITE,
    render: () => (
      <SearchField
        ariaLabel="Search prospects"
        value=""
        placeholder="Search prospects"
        inputWidth={150}
        onChange={noop}
      />
    ),
    ref: { surface: "admin", board: "Campaign", selector: 'label:has(input[aria-label="Search prospects"])' },
  },
  // The larger search looks the boards draw, one story each with its own board element as the ref.
  {
    id: "fields-admin-search-industry",
    surface: "admin",
    width: 230,
    background: WHITE,
    render: () => (
      <SearchField
        ariaLabel="Search business types"
        size={38}
        value=""
        placeholder="Search business types"
        inputWidth={180}
        onChange={noop}
      />
    ),
    ref: { surface: "admin", board: "Industry", selector: 'label:has(input[aria-label="Search business types"])' },
  },
  {
    id: "fields-admin-search-main",
    surface: "admin",
    width: 274,
    background: WHITE,
    render: () => (
      <SearchField
        ariaLabel="Search"
        size={44}
        value=""
        placeholder="Find a business or a number"
        inputWidth={220}
        onChange={noop}
      />
    ),
    ref: { surface: "admin", board: "Main", selector: 'label:has(input[aria-label="Search"])' },
  },
  // The board's Leads box is `flex: 1 1 360` beside the Businesses / People toggle, so its width is the row width minus the
  // toggle's, and the toggle's width is the width of its two words (905.5625 on macOS, and it varies a little by platform). The ref pins the
  // board box to this story's width (`pinWidth`), so both sides have one width on every platform.
  {
    id: "fields-admin-search-leads",
    surface: "admin",
    width: 900,
    background: WHITE,
    render: () => (
      <SearchField
        ariaLabel="Search industries and business types"
        size={48}
        value=""
        placeholder="Search 51 industries and 869 business types"
        onChange={noop}
      />
    ),
    ref: {
      surface: "admin",
      board: "Leads",
      selector: 'label:has(input[aria-label="Search industries and business types"])',
      pinWidth: true,
    },
  },
  {
    id: "fields-admin-search-page-live-empty",
    surface: "admin",
    width: 1144,
    background: WHITE,
    render: () => <SearchField ariaLabel="Search" size={56} value="" trailingText="" trailingLive onChange={noop} />,
  },
  {
    id: "fields-admin-number-readonly",
    surface: "admin",
    width: 374,
    background: WHITE,
    render: () => <NumberField ariaLabel="Value" value="72" readOnly onChange={noop} />,
  },
  {
    id: "fields-admin-search-page",
    surface: "admin",
    width: 1144,
    background: WHITE,
    render: () => (
      <SearchField ariaLabel="Search" size={56} value="bakery" trailingText="4 results" trailingLive onChange={noop} />
    ),
    ref: { surface: "admin", board: "Search", selector: "div:has(> input#sq)" },
  },
  {
    id: "fields-phone-text-labelled",
    surface: "phone",
    width: 350,
    background: WHITE,
    render: () => <PhoneField label="Business name" value="Kasi Coals" onChange={noop} />,
    ref: { surface: "client", board: "Start", selector: "div:has(> #bn)" },
  },
  {
    id: "fields-phone-text-placeholder",
    surface: "phone",
    width: 350,
    background: WHITE,
    render: () => <PhoneField ariaLabel="Link" value="" placeholder="Paste a link, or leave empty" onChange={noop} />,
    ref: { surface: "client", board: "Start", selector: "#lk" },
  },
  {
    id: "fields-phone-signin",
    surface: "phone",
    width: 350,
    background: WHITE,
    render: () => <PhoneField ariaLabel="Your WhatsApp number" size="large" type="tel" value="082 555 0142" onChange={noop} />,
    ref: { surface: "client", board: "SignIn", selector: "#num" },
  },
  {
    id: "fields-phone-textarea",
    surface: "phone",
    width: 350,
    background: WHITE,
    render: () => (
      <TextArea
        surface="phone"
        ariaLabel="Tell us in your own words"
        rows={3}
        value=""
        placeholder="For example: the solo plate is now R105"
        onChange={noop}
      />
    ),
    ref: { surface: "client", board: "Change", selector: "#chg" },
  },
  {
    id: "fields-chat-client",
    surface: "phone",
    width: 292,
    background: WHITE,
    render: () => <ChatInput ariaLabel="Your message" value="" placeholder="Type your question" onChange={noop} />,
    ref: { surface: "client", board: "CallBack", selector: 'input[aria-label="Your message"]' },
  },
  {
    id: "fields-chat-entrepreneur",
    surface: "phone",
    width: 294,
    background: WHITE,
    render: () => (
      <ChatInput ariaLabel="Message" weight="medium" value="" placeholder="Write to Nomsa" onChange={noop} />
    ),
    ref: { surface: "entrepreneur", board: "ChatClient", selector: "#m1" },
  },
  // Code entry: the one client Verify look on every surface that asks for a code.
  {
    id: "fields-otp-client-code",
    surface: "phone",
    width: 350,
    background: WHITE,
    render: () => <OtpField defaultValue="482" />,
    ref: { surface: "client", board: "Code", selector: '[role="group"][aria-label="Code"]' },
  },
  {
    id: "fields-otp-confirmed",
    surface: "phone",
    width: 316,
    background: WHITE,
    render: () => <OtpField value="482913" status="confirmed" />,
    ref: { surface: "client", board: "Verify", selector: '[role="group"][aria-label="Code"]', nth: 0 },
  },
  {
    id: "fields-otp-waiting",
    surface: "phone",
    width: 316,
    background: WHITE,
    render: () => <OtpField value="73" />,
    ref: { surface: "client", board: "Verify", selector: '[role="group"][aria-label="Code"]', nth: 1 },
  },
  {
    id: "fields-otp-error",
    surface: "phone",
    width: 316,
    background: WHITE,
    render: () => <OtpField value="731188" status="error" error="That code is not right. 2 tries left." />,
    // The boxes and the 13/18 message 6px under them (corrected board).
    ref: { surface: "client", board: "VerifyWrong", selector: 'div:has(> [role="group"][aria-label="Code"])', nth: 1 },
  },
  {
    id: "fields-otp-entrepreneur-code",
    surface: "phone",
    width: 350,
    background: WHITE,
    render: () => <OtpField value="482" />,
    ref: { surface: "entrepreneur", board: "Code", selector: '[role="group"][aria-label="Code"]' },
  },
  {
    id: "fields-otp-entrepreneur-signcode",
    surface: "phone",
    width: 350,
    background: WHITE,
    render: () => <OtpField value="482" />,
    ref: { surface: "entrepreneur", board: "SignCode", selector: '[role="group"][aria-label="Code"]' },
  },
];

// Live stories. Each has a few lines of output so the interaction tests can read what the handlers received.

function LiveText() {
  const [value, setValue] = useState("");
  return (
    <Live>
      <TextField label="Name" value={value} onChange={setValue} error={value === "" ? "Add your name" : undefined} />
      <output data-testid="out">{value}</output>
    </Live>
  );
}

function LiveNumber() {
  const [value, setValue] = useState("100");
  const [committed, setCommitted] = useState<string[]>([]);
  return (
    <Live>
      <NumberField
        ariaLabel="Value"
        value={value}
        onChange={setValue}
        onCommit={(text) => setCommitted((all) => [...all, text])}
        onCancel={() => setValue("100")}
        error={/^\d*$/.test(value) ? undefined : "Use numbers only"}
      />
      <output data-testid="committed">{committed.join(",")}</output>
    </Live>
  );
}

function LiveTextArea() {
  const [value, setValue] = useState("");
  return (
    <Live>
      <TextArea label="Reply" value={value} onChange={setValue} />
    </Live>
  );
}

function LiveSearch() {
  const [value, setValue] = useState("");
  return (
    <Live>
      <SearchField ariaLabel="Search clients" placeholder="Client name" value={value} onChange={setValue} />
    </Live>
  );
}

function LivePhone() {
  const [value, setValue] = useState("");
  return (
    <Live>
      <PhoneField label="Business name" value={value} onChange={setValue} />
    </Live>
  );
}

function LiveSignIn() {
  const [value, setValue] = useState("");
  return (
    <Live>
      <PhoneField label="Your WhatsApp number" size="large" type="tel" value={value} onChange={setValue} />
    </Live>
  );
}

function LiveChat() {
  const [value, setValue] = useState("");
  const [sent, setSent] = useState("");
  return (
    <Live>
      <ChatInput
        ariaLabel="Your message"
        value={value}
        onChange={setValue}
        onSubmit={(text) => {
          setSent(text);
          setValue("");
        }}
      />
      <output data-testid="out">{sent}</output>
    </Live>
  );
}

function LiveOtp({ failing }: { failing?: boolean }) {
  const [done, setDone] = useState("");
  const [value, setValue] = useState("");
  return (
    <Live>
      <OtpField
        value={value}
        onChange={setValue}
        onComplete={setDone}
        status={failing ? "error" : "default"}
        error={failing ? "Check the code" : undefined}
      />
      <output data-testid="out">{done}</output>
      {/* The next control after the code, so a test can tell that Tab leaves the group. */}
      <button type="button">Continue</button>
    </Live>
  );
}

// An uncontrolled, confirmed code: a test presses keys and pastes into it and reads the call count.
function LiveOtpConfirmed() {
  return (
    <Live>
      <OtpField defaultValue="482913" status="confirmed" onChange={counted()} onComplete={counted()} />
      <button type="button">Continue</button>
    </Live>
  );
}

// Two codes on one screen (client/Verify): each group has its own name.
function LiveOtpTwo() {
  return (
    <Live>
      <OtpField ariaLabel="Code from WhatsApp" defaultValue="73" />
      <OtpField ariaLabel="Code from email" defaultValue="" />
    </Live>
  );
}

function LiveDisabled() {
  return (
    <Live>
      <TextField ariaLabel="Name" value="Kasi Coals" disabled onChange={counted()} />
      <SearchField ariaLabel="Search clients" placeholder="Client name" value="" disabled onChange={counted()} />
      <OtpField value="73" disabled onChange={counted()} onComplete={counted()} />
    </Live>
  );
}

// The chat composer input has a disabled prop, so the "disabled fields do nothing" test needs one in this state.
function LiveDisabledChat() {
  return (
    <Live>
      <ChatInput ariaLabel="Your message" value="Hello" disabled onChange={counted()} onSubmit={counted()} />
    </Live>
  );
}

function live(id: string, surface: "admin" | "phone", width: number, element: () => JSX.Element, interactive = true): Story {
  return { id, surface, width, background: WHITE, render: element, interactive };
}

export const stories: Story[] = [
  ...variants,
  live("fields-live-text", "admin", 320, () => <LiveText />),
  live("fields-live-number", "admin", 320, () => <LiveNumber />),
  live("fields-live-textarea", "admin", 320, () => <LiveTextArea />),
  live("fields-live-search", "admin", 320, () => <LiveSearch />),
  live("fields-live-phone", "phone", 350, () => <LivePhone />),
  live("fields-live-signin", "phone", 350, () => <LiveSignIn />),
  live("fields-live-chat", "phone", 350, () => <LiveChat />),
  live("fields-live-otp", "phone", 350, () => <LiveOtp />),
  live("fields-live-otp-error", "phone", 350, () => <LiveOtp failing />),
  // A confirmed code has no tab stop, so the focus test (which tabs to the first control) does not apply.
  live("fields-live-otp-confirmed", "phone", 350, () => <LiveOtpConfirmed />, false),
  live("fields-live-otp-two", "phone", 350, () => <LiveOtpTwo />),
  // Not interactive for the focus test: nothing in it can take focus.
  { ...live("fields-live-disabled", "admin", 320, () => <LiveDisabled />, false), disabled: true },
  { ...live("fields-live-disabled-chat", "phone", 350, () => <LiveDisabledChat />, false), disabled: true },
];
