import type { SettingValue } from "./settingsForm.ts";

/** What a training step is: a lesson (it has minutes), the quiz (questions and the pass mark) or the practice call. */
export type TrainingStepVm =
  | { id: string; title: string; kind: "lesson"; minutes: number }
  | {
      id: string;
      title: string;
      kind: "quiz";
      questions: number;
      passAt: number;
    }
  | { id: string; title: string; kind: "practice" };

/** One topic of the guide inside the entrepreneur's app, and the screen of that app it opens from. */
export type GuideTopicVm = { id: string; title: string; opensFrom: string };

/**
 * The Settings, Training and guide screen's view model. The steps are in the order the admin sees them. `values` are the
 * saved settings by key: `training.must_pass.<step id>` for each step and `guide.walk_through` and `guide.reread_on_change`
 * for the two switches, as on or off. A key that is missing leaves its switch disabled.
 */
export type SettingsGuideVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The person may look and not change (a 403 on the settings): no bar, nothing editable. */
  readOnly?: boolean;
  steps: TrainingStepVm[];
  topics: GuideTopicVm[];
  values: Record<string, SettingValue | undefined>;
};
