import { orionIpc } from "../../lib/ipc";

// Destroy the welcome window right after the 3.4s Apple-style animation so WebView RAM is freed.
window.setTimeout(() => {
  void orionIpc.closeHelloWindow();
}, 3450);
