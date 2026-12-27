// 計算書PDFを画面と別の処理で作る。フォントを含む大きなファイルなので、頼まれたときに初めて読む。
import init, { pdf } from './gen/wasm_report.js';

let ready: Promise<unknown> | undefined;

self.onmessage = async (e: MessageEvent<{ id: number; files: string; wasm: string }>) => {
  const trustedOrigin = self.location.origin;
  if (e.origin && e.origin !== trustedOrigin) {
    console.warn(`Rejected message from untrusted origin: ${e.origin}`);
    return;
  }

  const { id, files, wasm } = e.data;
  try {
    ready ??= init({ module_or_path: wasm });
    await ready;
    const bytes = pdf(files);
    (self as unknown as Worker).postMessage({ id, bytes }, [bytes.buffer]);
  } catch (error) {
    ready = undefined;
    self.postMessage({ id, error: String(error) });
  }
};
