import { beforeEach, describe, expect, it, vi } from "vitest";
import { MockBackend } from "../ipc/mock";
import { createAppStore } from "../state/store";

const VISE = { name: "VISE", url: "https://github.com/letilav0/VISE" };

async function setup() {
  const backend = new MockBackend();
  const store = createAppStore(backend);
  const [mod] = (await backend.catalog.search({ q: "" } as never)).items;
  const real = backend.catalog.detail.bind(backend.catalog);
  vi.spyOn(backend.catalog, "detail").mockImplementation(async (id) => ({ ...(await real(id)), needs: [], externalNeeds: [VISE] }));
  const install = vi.spyOn(backend.catalog, "install");
  return { store, install, ident: mod!.ident };
}

describe("installing a mod that needs something from elsewhere", () => {
  beforeEach(() => localStorage.clear());

  it("asks first, and installs only on yes", async () => {
    const { store, install, ident } = await setup();
    await store.getState().installFromCatalog(ident);
    expect(store.getState().installAsk?.external).toEqual([VISE]);
    expect(install).not.toHaveBeenCalled();
    store.getState().answerInstall(true);
    expect(install).toHaveBeenCalledWith(ident);
  });

  it("does not install on no", async () => {
    const { store, install, ident } = await setup();
    await store.getState().installFromCatalog(ident);
    store.getState().answerInstall(false);
    store.getState().answerInstall(true); // the dialog closing after an answer changes nothing
    expect(install).not.toHaveBeenCalled();
    expect(store.getState().installAsk).toBeNull();
  });

  it("does not ask about something the person already has", async () => {
    localStorage.setItem("hz.externalHave", JSON.stringify([VISE.url]));
    const { store, install, ident } = await setup();
    await store.getState().installFromCatalog(ident);
    expect(store.getState().installAsk).toBeNull();
    expect(install).toHaveBeenCalledWith(ident);
  });
});
