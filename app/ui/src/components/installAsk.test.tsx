import { beforeEach, describe, expect, it, vi } from "vitest";
import { MockBackend } from "../ipc/mock";
import { externalKey } from "../lib/externalNeeds";
import { createAppStore } from "../state/store";

const VISE = { name: "VISE", url: "https://github.com/letilav0/VISE" };

async function setup(extra: object = { externalNeeds: [VISE] }) {
  const backend = new MockBackend({ simulate: false });
  const store = createAppStore(backend);
  const [a, b] = (await backend.catalog.search({ q: "" } as never)).items;
  const real = backend.catalog.detail.bind(backend.catalog);
  const detail = vi.spyOn(backend.catalog, "detail").mockImplementation(async (id) => ({ ...(await real(id)), needs: [], ...extra }));
  const install = vi.spyOn(backend.catalog, "install").mockResolvedValue({ id: "t", ident: "x", rev: "1.0.0", state: "queued" } as never);
  const first = () => store.getState().installAsks[0]!;
  return { store, install, detail, first, one: a!.ident, two: b!.ident };
}

describe("installing a mod with something to know", () => {
  beforeEach(() => localStorage.clear());

  it("asks first, and installs only on yes", async () => {
    const { store, install, first, one } = await setup();
    await store.getState().installFromCatalog(one);
    expect(first().external).toEqual([VISE]);
    expect(install).not.toHaveBeenCalled();
    store.getState().answerInstall(first().key, true);
    await vi.waitFor(() => expect(install).toHaveBeenCalledWith(one));
  });

  it("does not install on no, and the dialog closing after an answer changes nothing", async () => {
    const { store, install, first, one } = await setup();
    await store.getState().installFromCatalog(one);
    const { key } = first();
    store.getState().answerInstall(key, false);
    store.getState().answerInstall(key, true);
    expect(install).not.toHaveBeenCalled();
    expect(store.getState().installAsks).toEqual([]);
  });

  it("keeps every question when several come at once, and asks once per mod", async () => {
    const { store, one, two } = await setup();
    const get = store.getState();
    await Promise.all([get.installFromCatalog(one), get.installFromCatalog(two), get.installFromCatalog(one)]);
    expect(store.getState().installAsks.map((a) => a.items[0]!.ident).sort()).toEqual([one, two].sort());
  });

  it("asks once for a whole bundle, for a chosen version, and about unpublished source", async () => {
    const { store, first, one, two } = await setup({ closedSource: true });
    await store.getState().installMany([one, two]);
    expect(first().items.map((i) => i.ident)).toEqual([one, two]);
    expect(first().closed).toHaveLength(2);
    await store.getState().installFromCatalog(one, "2.0.0-beta.1");
    expect(store.getState().installAsks[1]!.items).toEqual([{ ident: one, rev: "2.0.0-beta.1" }]);
  });

  it("installs nothing when what a mod needs can't be read", async () => {
    const { store, install, detail, one } = await setup();
    detail.mockRejectedValue(new Error("the server is busy"));
    await store.getState().installFromCatalog(one);
    expect(install).not.toHaveBeenCalled();
    expect(store.getState().toasts.at(-1)!.text).toContain("busy");
  });

  it("does not ask about something the person already has, unless it is another version", async () => {
    localStorage.setItem("hz.externalHave", JSON.stringify([externalKey(VISE)]));
    const { store, install, one, two, detail } = await setup();
    await store.getState().installFromCatalog(one);
    expect(store.getState().installAsks).toEqual([]);
    expect(install).toHaveBeenCalledWith(one);
    const real = await detail.getMockImplementation()!(two);
    detail.mockResolvedValue({ ...real, externalNeeds: [{ ...VISE, version: "2.0" }] });
    await store.getState().installFromCatalog(two);
    expect(store.getState().installAsks).toHaveLength(1);
  });

  it("asks about what the chosen version needs, not the newest", async () => {
    const { store, detail, first, one } = await setup({});
    const page = await detail.getMockImplementation()!(one);
    const old = { name: "Old Loader", url: "https://github.com/a/old" };
    detail.mockResolvedValue({ ...page, externalNeeds: [VISE], versions: [{ ...page.versions[0]!, rev: "0.9.0", requires: { needs: [], externalNeeds: [old] } }] });
    await store.getState().installFromCatalog(one, "0.9.0");
    expect(first().external).toEqual([old]);
  });

  it("says once what an installed mod needs from outside, however it got there", async () => {
    const backend = new MockBackend({ simulate: false });
    const list = backend.library.list.bind(backend.library);
    vi.spyOn(backend.library, "list").mockImplementation(async () => (await list()).map((m, i) => (i === 0 ? { ...m, externalNeeds: [VISE] } : m)));
    const store = createAppStore(backend);
    const said = () => store.getState().toasts.filter((t) => t.text.includes("from outside HorizonMods"));
    await store.getState().refresh();
    await store.getState().refresh();
    expect(said()).toHaveLength(1);
  });

  it("names each mod of a chain, not the deepest one twice", async () => {
    const { store, detail, first, one } = await setup({});
    const page = await detail.getMockImplementation()!(one);
    const chain: Record<string, string> = { "a/a": "b/b", "b/b": "c/c" };
    detail.mockImplementation(async (id) => ({ ...page, title: `T ${id}`, externalNeeds: [], needs: chain[id] ? [{ ident: chain[id]!, range: "*" }] : [] }));
    await store.getState().installFromCatalog("a/a");
    expect(first().needs).toEqual([{ ident: "b/b", title: "T b/b" }, { ident: "c/c", title: "T c/c" }]);
  });

  it("leaves out only the mod of a bundle whose page can't be read", async () => {
    const { store, install, detail, one, two } = await setup({});
    const page = await detail.getMockImplementation()!(one);
    detail.mockImplementation(async (id) => {
      if (id === one) throw new Error("the server is busy");
      return { ...page, externalNeeds: [] };
    });
    await store.getState().installMany([one, two]);
    expect(install.mock.calls).toEqual([[two]]);
    expect(store.getState().toasts.some((t) => t.text.startsWith("Left out"))).toBe(true);
  });

  it("says it right after a download, and its button asks to show the mod", async () => {
    const backend = new MockBackend({ simulate: false });
    const list = backend.library.list.bind(backend.library);
    vi.spyOn(backend.library, "list").mockImplementation(async () => (await list()).map((m, i) => (i === 0 ? { ...m, externalNeeds: [VISE] } : m)));
    const store = createAppStore(backend);
    (backend as unknown as { emit(e: string, p: unknown): void }).emit("library", undefined);
    await vi.waitFor(() => expect(store.getState().toasts.at(-1)?.action?.label).toBe("Show"));
    store.getState().toasts.at(-1)!.action!.run();
    expect(store.getState().reveal).toBe(store.getState().mods[0]!.ident);
    expect(store.getState().selected).toBe(store.getState().mods[0]!.ident);
  });
});
