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
});
