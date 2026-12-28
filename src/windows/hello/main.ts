import { orionIpc } from "../../lib/ipc";

// Destroy the welcome window right after the 2.8s animation so WebView RAM is freed immediately.
window.setTimeout(() => {
  void orionIpc.closeHelloWindow();
}, 2850);
