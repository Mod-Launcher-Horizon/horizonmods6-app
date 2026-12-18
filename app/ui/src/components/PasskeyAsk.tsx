import { useApp, useAppStore, useBackend } from "../state/store";
import { Modal } from "./ui";
import { ConfirmBanner } from "./SecurityPanel";

const SITE = "https://horizonmods.horizon-gateway.workers.dev";

/**
 * Shown when the server says an action needs a fresh passkey check (a Maximum account doing something risky: deleting or publishing a mod,
 * repositories, staff work). The check happens on the website; then the action that was refused is tried again.
 */
export function PasskeyAsk() {
  const backend = useBackend();
  const ask = useApp((s) => s.passkeyAsk);
  const toast = useApp((s) => s.toast);
  const store = useAppStore();
  const clear = () => store.setState({ passkeyAsk: null });
  if (!ask) return null;
  return (
    <Modal title="Confirm with your passkey" onClose={clear}>
      <ConfirmBanner
        onOpen={() => void backend.account.confirmCode().then((code) => backend.system.openUrl(`${SITE}/stepup?code=${encodeURIComponent(code)}`)).catch((e: unknown) => toast("error", e instanceof Error ? e.message : String(e)))}
        onRetry={() => { clear(); void ask.retry(); }}
        onCancel={clear}
      />
    </Modal>
  );
}
