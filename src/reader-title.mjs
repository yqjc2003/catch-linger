// Only suppress the metadata title when the first rendered heading matches it.
export function repeatsReaderTitle(title, firstHeading, headingTag) {
  const normalize = (text) => text.normalize('NFKC').replace(/\s+/gu, '').replace(/[。.!！?？]+$/u, '').toLocaleLowerCase();
  const normalized = normalize(title);
  return headingTag === 'H1' && !!normalized && normalized === normalize(firstHeading);
}
