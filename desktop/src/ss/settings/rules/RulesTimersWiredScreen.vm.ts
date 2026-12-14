// The wired Rules and timers screen's view model (admin/SettingsRules), as the harness hands it to the screen. The values
// the screen draws come from its fake relay, not from this model: the model only carries the frame state the relay does
// not hold (the first-paint unsaved bar and the nav needs count), which the wired screen forwards to the route.
export type { RulesTimersVm } from "./RulesTimersScreen.vm.ts";
