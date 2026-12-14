// `node --import <this file> --test ...`: lets the tests import .tsx files. See hooks.mjs.
import { register } from "node:module";

register("./hooks.mjs", import.meta.url);
