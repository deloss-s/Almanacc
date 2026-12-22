/** Reads a text file. Old programs do not write UTF-8. */
export function decode(content: ArrayBuffer, language: string) {
  const bytes = new Uint8Array(content);
  if (bytes[0] === 0xff && bytes[1] === 0xfe)
    return new TextDecoder("utf-16le").decode(content);
  if (bytes[0] === 0xfe && bytes[1] === 0xff)
    return new TextDecoder("utf-16be").decode(content);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(content);
  } catch {
    const isCyrillic = /^(ru|uk|be|bg)/.test(language);
    return new TextDecoder(isCyrillic ? "windows-1251" : "windows-1252").decode(
      content,
    );
  }
}
