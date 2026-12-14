// client/Brand behaviour: the logo and colours come from the view model, Save and Send report, and the rebrand offer is gone
// on the plan that includes it. The pixels and copy: test:screens (client/Brand).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { BrandVm } from "./Brand.vm.ts";

const vm = fixture<BrandVm>("Brand");
setupDom();

async function open(props: Record<string, unknown> = {}, v: BrandVm = vm) {
  const { BrandScreen } = await import("./Brand.tsx");
  const view = await draw(BrandScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: BrandVm) => view.show({ vm: next, ...props } as never),
  };
}

test("brand: the colours Charcoal, Ember, Flame, Cream, the logo and both actions", async () => {
  const { body } = await open();
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "My brand");
  const names = [...document.querySelectorAll(".ss-swatch__name")].map(
    (n) => n.textContent,
  );
  assert.deepEqual(names, ["Charcoal", "Ember", "Flame", "Cream"]);
  assert.ok(body.getByText("KASI COALS"));
  assert.ok(body.getByText("SHISA NYAMA"));
  assert.ok(body.getByRole("button", { name: "Save my logo" }));
  assert.ok(body.getByRole("button", { name: "Send to WhatsApp" }));
});

test("Save my logo and Send to WhatsApp each report once", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onSave: () => seen.push("save"),
    onSend: () => seen.push("send"),
  });
  fireEvent.click(body.getByRole("button", { name: "Save my logo" }));
  fireEvent.click(body.getByRole("button", { name: "Send to WhatsApp" }));
  assert.deepEqual(seen, ["save", "send"]);
});

test("the offer reads A full rebrand comes with the R1,500 plan, along with a post every day, with See the R1,500 plan", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onSeePlan: (event: { preventDefault(): void }) => {
      seen.push("plan");
      event.preventDefault();
    },
  });
  assert.ok(body.getByText("Want a new logo and look?"));
  assert.ok(
    body.getByText(
      "A full rebrand comes with the R1,500 plan, along with a post every day.",
    ),
  );
  const link = body.getByRole("link", { name: "See the R1,500 plan" });
  assert.equal(link.getAttribute("href"), "/brand/pick");
  fireEvent.click(link);
  assert.deepEqual(seen, ["plan"]);
});

test("the offer is absent on the R1,500 plan", async () => {
  const { upgradeMonthlyCents: _gone, ...top } = vm;
  const { body } = await open({}, top);
  assert.ok(body.queryByText("Want a new logo and look?") === null);
  assert.ok(body.queryByRole("link", { name: /See the/ }) === null);
});

test("the logo and the colours follow a new view model", async () => {
  const { body, show } = await open();
  show({
    ...vm,
    logo: {
      name: "THEMBA BRAAI",
      tagline: "FIRE AND SMOKE",
      background: "#FFF7ED",
      color: "#1C1917",
    },
    colours: [{ name: "Smoke", color: "#4B4B54" }],
  });
  assert.ok(body.getByText("THEMBA BRAAI"));
  assert.ok(body.queryByText("KASI COALS") === null);
  const names = [...document.querySelectorAll(".ss-swatch__name")].map(
    (n) => n.textContent,
  );
  assert.deepEqual(names, ["Smoke"]);
});
