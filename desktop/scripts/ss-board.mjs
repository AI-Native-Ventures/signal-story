// Which board a registry key is checked against. One rule, shared by the pixel spec, the registry test and
// `test:screens --changed`: a key is `<surface>/<Board>` and names its own board, unless REF_SELECTORS gives it a `board`
// (a crop screen that draws one part of another board, such as admin/AgentsControlBanner).

/**
 * @param {string} key "<surface>/<Name>"
 * @param {Record<string, { board?: string }>} refSelectors REF_SELECTORS from src/ss/harness/screens.ts
 * @returns {{ surface: string, board: string, path: string }} path is "<surface>/<Board>", the board file under ui-refs/html
 */
export function boardOf(key, refSelectors) {
  const [surface = "", name = ""] = key.split("/");
  const board = refSelectors[key]?.board ?? name;
  return { surface, board, path: `${surface}/${board}` };
}
