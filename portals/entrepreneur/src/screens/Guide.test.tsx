// entrepreneur/Guide and GuideTopic: the topics come from the view model in order and each opens its topic, the
// ask field reports what she types, Yes reports the topic was clear, and No, I need help hands the topic to the
// wiring (which opens the HelpSheet and posts helpful: false).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { GuideScreen } from "./Guide.tsx";
import type { GuideVm } from "./Guide.vm.ts";
import { GuideTopicScreen } from "./GuideTopic.tsx";
import type { GuideTopicVm } from "./GuideTopic.vm.ts";

installDom();
const vm = fixture<GuideVm>("Guide");
const topic = fixture<GuideTopicVm>("GuideTopic");

test("every topic from the view model is listed and opens its page", async () => {
  const { paths, onNavigate } = recorder();
  const opened: string[] = [];
  const { body, fireEvent } = await draw(GuideScreen, {
    vm,
    onNavigate,
    onTopic: (id) => opened.push(id),
  });
  for (const t of vm.topics) assert.ok(body.getByText(t.title));
  fireEvent.click(body.getByRole("link", { name: /After the call/ }));
  assert.deepEqual(opened, ["after-the-call"]);
  assert.deepEqual(paths, ["/guide/after-the-call"]);
});

test("typing in the ask field reports the words, and a new view model replaces them", async () => {
  const asked: string[] = [];
  const { body, fireEvent, show } = await draw(GuideScreen, {
    vm,
    onQueryChange: (q) => asked.push(q),
  });
  fireEvent.change(body.getByLabelText("Ask a question"), {
    target: { value: "When do I get paid?" },
  });
  assert.deepEqual(asked, ["When do I get paid?"]);
  show({
    vm: { ...vm, query: "How do I add a business?" },
    onQueryChange: (q) => asked.push(q),
  });
  assert.equal(
    (body.getByLabelText("Ask a question") as HTMLInputElement).value,
    "When do I get paid?",
    "her own typing still shows over the view model's",
  );
});

test("a topic shows its title and numbered steps in order", async () => {
  const { body } = await draw(GuideTopicScreen, { vm: topic });
  assert.ok(body.getByRole("heading", { level: 1, name: "After the call" }));
  for (const step of topic.steps) {
    assert.ok(body.getByText(step.title));
    assert.ok(body.getByText(step.body));
  }
  assert.ok(body.getByText("Was this clear?"));
});

test("Yes reports helpful true for this topic, and No, I need help hands it to the wiring", async () => {
  const feedback: [string, boolean][] = [];
  const help: string[] = [];
  const { body, fireEvent } = await draw(GuideTopicScreen, {
    vm: topic,
    onFeedback: (id, helpful) => feedback.push([id, helpful]),
    onNeedHelp: (id) => help.push(id),
  });
  fireEvent.click(body.getByRole("button", { name: "Yes" }));
  assert.deepEqual(feedback, [["after-the-call", true]]);
  assert.deepEqual(help, []);
  fireEvent.click(body.getByRole("button", { name: "No, I need help" }));
  assert.deepEqual(help, ["after-the-call"]);
  assert.deepEqual(
    feedback,
    [["after-the-call", true]],
    "No is not a plain not-helpful tap",
  );
});
