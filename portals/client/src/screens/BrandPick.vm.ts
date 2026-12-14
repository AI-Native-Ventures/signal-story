import type { BrandLogo } from "./Brand.vm.ts";

/** The three ideas offered, in order. */
export type LogoOptionId = "a" | "b" | "c";

export type LogoOption = BrandLogo & {
  id: LogoOptionId;
  /** How the wordmark is set: the size and spacing of the letters. Option A is the default. */
  lettering?: "default" | "spaced" | "large";
};

/** The Pick your new logo screen's view model. */
export type BrandPickVm = {
  /** The business, the grey name in the top bar and in the line under the title. */
  businessName: string;
  options: readonly LogoOption[];
  /** The option picked at the start. Option A is the board's. */
  pick: LogoOptionId;
};
