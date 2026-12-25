import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { FilePicker, collapse, defaultLeftOut } from "./components/FilePicker";
import { junkFiles } from "./lib/files";

afterEach(cleanup);

const FILES = ["README.md", ".github/ci.yml", "assets/a.cfg", "assets/b.cfg", "src/main.rs", "src/lib.rs", "plugin/tide.dll"];

describe("what is left out", () => {
  it("starts with hidden files, the readme and source code, and says it in the shortest way", () => {
    expect(defaultLeftOut(FILES).sort()).toEqual([".github/ci.yml", "README.md", "src/lib.rs", "src/main.rs"]);
    expect(defaultLeftOut(["docs/README.md", "LICENSE", "assets/license-notes.txt"])).toEqual(["LICENSE"]);
    expect(collapse(FILES, new Set(["src/main.rs", "src/lib.rs", ".github/ci.yml", "assets/a.cfg"])).sort()).toEqual([".github/", "assets/a.cfg", "src/"]);
    expect(collapse(FILES, new Set())).toEqual([]);
  });

  it("also starts with keys, passwords and private notes, but not assets that only sound secret (issue 76)", () => {
    const files = ["id_ed25519", "keys/id_rsa.pub", "deploy/server.pem", "TODO private notes.txt", "config/api-token.json", "credentials", "my passwords.md",
      "assets/fog/fog.pak", "assets/secret_cave.png", "secret-island/map.bin", "notes/changelog.txt", "tokenizer.dll"];
    expect(defaultLeftOut(files).sort()).toEqual(["TODO private notes.txt", "config/api-token.json", "credentials", "deploy/server.pem", "id_ed25519", "keys/id_rsa.pub", "my passwords.md"]);
  });
});

function Harness({ onOut }: { onOut(o: Set<string>): void }) {
  const [out, setOut] = useState(new Set(defaultLeftOut(FILES)));
  return <FilePicker files={FILES} out={out} onChange={(n) => { setOut(n); onOut(n); }} />;
}

it("a plugin's repository starts with only what players need", () => {
  const code = ["Cargo.lock", "Cargo.toml", "src/lib.rs", "native/CMakeLists.txt", "native/hook.cpp", "native/hook.h", "Tide.sln", "Tide/Tide.csproj", "Tide/Main.cs"];
  expect(defaultLeftOut([...code, "tide.dll", "libtide.so", "mod.toml", "pack.json", "src/sky.dds", "assets/a.cfg"])).toEqual(code);
});

describe("the file picker", () => {
  it("leaves a whole folder out with one click, a single file with another, and goes back to the suggestion", async () => {
    let now = new Set<string>();
    const user = userEvent.setup();
    render(<Harness onOut={(o) => (now = o)} />);
    expect(screen.getByText("3 of 7")).toBeInTheDocument();
    await user.click(screen.getByRole("checkbox", { name: "Include src/" }));
    expect([...now].sort()).toEqual([".github/ci.yml", "README.md"]);
    expect(screen.getByText("5 of 7")).toBeInTheDocument();
    await user.click(screen.getByRole("checkbox", { name: "Include src/" }));
    expect([...now].sort()).toEqual([".github/ci.yml", "README.md", "src/lib.rs", "src/main.rs"]);
    expect(screen.getByText("3 of 7")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open assets" }));
    await user.click(screen.getByRole("checkbox", { name: "Include assets/a.cfg" }));
    expect(screen.getByRole("checkbox", { name: "Include assets/" })).toBePartiallyChecked();
    await user.click(screen.getByRole("button", { name: "Include all" }));
    expect(now.size).toBe(0);
    await user.click(screen.getByRole("button", { name: "Back to the suggestion" }));
    expect([...now].sort()).toEqual([".github/ci.yml", "README.md", "src/lib.rs", "src/main.rs"]);
  });
});

it("starts with system and tool files left off", () => {
  const junk = ["Thumbs.db", "art/desktop.ini", "__MACOSX/a.bin", "tools/node_modules/x/index.js", "secret.env"];
  expect(junkFiles([...junk, "assets/a.cfg", "environment/sky.dds"])).toEqual(junk);
});
