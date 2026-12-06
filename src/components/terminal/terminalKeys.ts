/**
 * The letters of the keyboard, in every layout the user may type in.
 *
 * The same shortcut was detected in three places — the desktop pane, the
 * mobile pane and the clipboard — and each copy carried its own list of the
 * Russian letters. A shortcut that worked in one pane silently did nothing
 * in another.
 *
 * The letter is matched three ways: the character the key produced, the
 * physical key (`event.code`) and the letter of the Russian layout. The
 * physical key alone would be enough, but the layout check keeps the
 * shortcut alive when the browser reports a character the layout does not
 * agree with.
 */

/** The Russian (JCUKEN) layout: the letter a Latin key produces. */
const JCUKEN: Record<string, string> = {
  a: 'ф',
  b: 'и',
  c: 'с',
  d: 'в',
  e: 'у',
  f: 'а',
  g: 'п',
  h: 'р',
  i: 'ш',
  j: 'о',
  k: 'л',
  l: 'д',
  m: 'ь',
  n: 'т',
  o: 'щ',
  p: 'з',
  q: 'й',
  r: 'к',
  s: 'ы',
  t: 'е',
  u: 'г',
  v: 'м',
  w: 'ц',
  x: 'ч',
  y: 'н',
  z: 'я',
};

/**
 * Is this the key the user pressed?
 *
 * `letter` is the Latin letter of the shortcut, in lower case.
 */
export function isKey(event: KeyboardEvent, letter: string): boolean {
  const lower = letter.toLowerCase();
  if (event.key.toLowerCase() === lower) return true;
  if (event.code === `Key${letter.toUpperCase()}`) return true;

  const cyrillic = JCUKEN[lower];
  return !!cyrillic && (event.key === cyrillic || event.key === cyrillic.toUpperCase());
}
