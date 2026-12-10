// The Signal Story library's own CSS: fonts, tokens (`--ss-*`) and the component sheets. Components do not import their
// own CSS, so whoever draws them loads these once. They hold only `@font-face`, `:root` custom properties and `ss-*`
// classes, so they sit beside Colony's styles without touching them.
import "../../../../packages/ui/src/fonts.css";
import "../../../../packages/ui/src/tokens/tokens.css";

import.meta.glob("../../../../packages/ui/src/**/*.css", { eager: true });
