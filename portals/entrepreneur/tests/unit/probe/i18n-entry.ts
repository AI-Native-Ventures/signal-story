// A third entry the bundle test adds to the real build (tests/unit/bundle.test.ts). The portal has no screen yet, so nothing
// else in the shipped bundle reads a string and the string list would be tree-shaken away; this keeps the catalogue and so
// proves WHICH string files the portal's build condition picks. It is never part of the shipped app.
import { t } from "@signal-story/i18n";

(globalThis as { __probe?: typeof t }).__probe = t;
