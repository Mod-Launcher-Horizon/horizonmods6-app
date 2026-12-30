const WORDS: [string, string][] = [
  ["Stock", "The game as it was, with no mods."],
  ["Conflict", "Two mods change the same file. The one lower in Sequence wins."],
  ["Sequence", "The order mods are applied in."],
  ["Loadout", "A saved set of mods that are on, to switch between."],
  ["Pin", "Keep one version of a mod and do not offer updates for it."],
  ["Game port", "A program that runs the game where it cannot start by itself."],
  ["Plugin, Hook", "A mod with a program inside. It runs with your game."],
  ["Safe launch", "Turns mods off in halves until the one that breaks the game is found."],
  ["Hardlink or copy", "The two ways mod files are put into the game folder. A hardlink takes no extra space."],
];

export function Words() {
  return (
    <details className="mv-more"><summary>Words used here</summary>
      <dl className="words">{WORDS.map(([w, means]) => <div key={w}><dt>{w}</dt><dd className="muted">{means}</dd></div>)}</dl>
    </details>
  );
}
