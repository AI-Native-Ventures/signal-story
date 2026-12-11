// The library's styles, which the app loads once: fonts, tokens, then every component sheet (components do not import
// their own CSS: whoever draws them loads the sheets). No Colony CSS, no Tailwind.
import "../../../packages/ui/src/fonts.css";
import "../../../packages/ui/src/tokens/tokens.css";

import.meta.glob("../../../packages/ui/src/**/*.css", { eager: true });
