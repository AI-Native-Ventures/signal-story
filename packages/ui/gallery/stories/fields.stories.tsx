import { type JSX, useState } from "react";
import { ChatInput } from "../../src/fields/ChatInput.tsx";
import { NumberField } from "../../src/fields/NumberField.tsx";
import { OtpField } from "../../src/fields/OtpField.tsx";
import { PhoneField } from "../../src/fields/PhoneField.tsx";
import { SearchField } from "../../src/fields/SearchField.tsx";
import { SelectField } from "../../src/fields/SelectField.tsx";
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
    render: () => <TextField label="Your name" value="Edmund M." onChange={noop} />,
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
  // The two search variants below have no ref. admin/Clients and admin/Campaign draw an unstyled
  // <input type="search"> whose browser padding (2px a side) pushes the text 2px right; the approved
  // Component states cell (checked by the fields-admin-field-search-* stories) draws none, and the component follows it.
  {
    id: "fields-admin-search-fill",
    surface: "admin",
    width: 780.703125,
    background: WHITE,
    render: () => (
      <SearchField ariaLabel="Search clients" value="" placeholder="Client name or number" onChange={noop} />
    ),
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
    render: () => <OtpField value="731188" status="error" />,
    ref: { surface: "client", board: "VerifyWrong", selector: '[role="group"][aria-label="Code"]', nth: 1 },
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
  return (
    <Live>
      <NumberField
        ariaLabel="Value"
        value={value}
        onChange={setValue}
        error={/^\d*$/.test(value) ? undefined : "Use numbers only"}
      />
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

function LiveSelect() {
  const [open, setOpen] = useState(false);
  const [clicks, setClicks] = useState(0);
  return (
    <Live>
      <SelectField
        ariaLabel="Period"
        expanded={open}
        onClick={() => {
          setOpen((o) => !o);
          setClicks((c) => c + 1);
        }}
      >
        Today
      </SelectField>
      <output data-testid="out">{clicks}</output>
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
    </Live>
  );
}

function LiveDisabled() {
  return (
    <Live>
      <TextField ariaLabel="Name" value="Kasi Coals" disabled onChange={counted()} />
      <SearchField ariaLabel="Search clients" placeholder="Client name" value="" disabled onChange={counted()} />
      <SelectField ariaLabel="Period" disabled onClick={counted()}>
        Today
      </SelectField>
      <OtpField value="73" disabled onChange={counted()} onComplete={counted()} />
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
  live("fields-live-select", "admin", 320, () => <LiveSelect />),
  live("fields-live-phone", "phone", 350, () => <LivePhone />),
  live("fields-live-signin", "phone", 350, () => <LiveSignIn />),
  live("fields-live-chat", "phone", 350, () => <LiveChat />),
  live("fields-live-otp", "phone", 350, () => <LiveOtp />),
  live("fields-live-otp-error", "phone", 350, () => <LiveOtp failing />),
  // Not interactive for the focus test: nothing in it can take focus.
  { ...live("fields-live-disabled", "admin", 320, () => <LiveDisabled />, false), disabled: true },
];
