/** The native bridge is available only in the Workbench desktop window. */
interface WebView {
  postMessage(message: string): void;
  addEventListener(name: 'message', listener: (event: MessageEvent<string>) => void): void;
}

const webview = (window as Window & { chrome?: { webview?: WebView } }).chrome?.webview;
export const desktop = location.origin === 'http://tauri.localhost' ? webview : undefined;
