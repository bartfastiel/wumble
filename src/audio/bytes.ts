// The bytes behind an address – or behind a data URL, which is how the single-file build carries its files.
const DATA_URL = /^data:[^,]*;base64,/;

export const bytesOf = async (url: string): Promise<ArrayBuffer> => {
  if (DATA_URL.test(url)) return Uint8Array.from(atob(url.replace(DATA_URL, '')), (c) => c.codePointAt(0) ?? 0).buffer;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${String(response.status)}`);
  return response.arrayBuffer();
};
